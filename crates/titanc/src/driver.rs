//! Driver: amarra lexer → parser → checker → codegen e invoca o `cargo` para
//! produzir o executável nativo (PRD.md, T7).
//!
//! Fluxo (`compile`):
//! 1. resolve o conjunto de fontes (`grafo::resolver`, T80) — um arquivo só,
//!    ou os módulos declarados no `titan.toml` em ordem topológica — e passa
//!    cada um pelo checker;
//! 2. gera `<out_dir>/<nome>/src/main.rs` e `<out_dir>/<nome>/Cargo.toml`
//!    (com `titan-runtime` e uma entrada por capability importada por
//!    **qualquer** módulo do grafo, cada uma referenciada por caminho
//!    absoluto, T43 e T83);
//! 3. invoca `cargo build --release` nesse diretório;
//! 4. copia o executável para o diretório atual como `<nome>`.
//!
//! Duas armadilhas do Cargo evitadas aqui (PRD.md, T7):
//! - o `Cargo.toml` gerado leva um `[workspace]` **vazio**, senão o cargo
//!   tenta anexá-lo ao workspace pai e a build quebra;
//! - cada dependência é referenciada por **caminho absoluto**, sem rede nem
//!   registry.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::checker::{self, CheckError};
use crate::codegen::{self, CodegenError};
use crate::grafo::{self, Grafo, GrafoError};
use crate::lexer::LexError;
use crate::parser::ParseError;
use crate::traducoes;

/// Qualquer etapa do pipeline pode falhar; todo caso vira uma mensagem em
/// português, nunca panic (PRD.md, convenções de trabalho).
#[derive(Debug)]
pub enum CompileError {
    Lex(LexError),
    Parse(ParseError),
    Check(Vec<CheckError>),
    /// Falha ao resolver o conjunto de fontes: manifesto inválido, módulo
    /// declarado que não existe, `import` que não resolve, ciclo (T80).
    Grafo(GrafoError),
    Codegen(CodegenError),
    Io {
        context: String,
        source: std::io::Error,
    },
    CargoFailed {
        status: std::process::ExitStatus,
    },
    /// O programa usa algo que o alvo JS não tem (T123).
    Js(crate::js::ErroJs),
    /// Uma migração de `migracoes/` que não se lê ou não confere (T153),
    /// ou modelos que não cabem num esquema.
    Migracao(String),
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CompileError::Lex(e) => write!(f, "{e}"),
            CompileError::Parse(e) => write!(f, "{e}"),
            CompileError::Check(errs) => {
                let messages: Vec<String> = errs.iter().map(|e| e.to_string()).collect();
                write!(f, "{}", messages.join("\n"))
            }
            CompileError::Grafo(e) => write!(f, "{e}"),
            CompileError::Codegen(e) => write!(f, "{e}"),
            CompileError::Io { context, source } => {
                write!(f, "{context}: {source}")
            }
            CompileError::CargoFailed { status } => {
                write!(f, "'cargo build --release' falhou ({status}).")
            }
            CompileError::Js(e) => write!(f, "{e}"),
            CompileError::Migracao(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for CompileError {}

impl From<LexError> for CompileError {
    fn from(e: LexError) -> Self {
        CompileError::Lex(e)
    }
}

impl From<CodegenError> for CompileError {
    fn from(e: CodegenError) -> Self {
        CompileError::Codegen(e)
    }
}

impl From<ParseError> for CompileError {
    fn from(e: ParseError) -> Self {
        CompileError::Parse(e)
    }
}

impl From<GrafoError> for CompileError {
    /// Erro léxico e sintático de um módulo cai nas variantes que o driver
    /// já tinha, e não em [`CompileError::Grafo`]: quem distingue as etapas
    /// do pipeline pelo tipo do erro (o LSP, os testes) continua vendo
    /// `Lex`/`Parse` onde sempre viu. [`CompileError::Grafo`] fica para o
    /// que é genuinamente novo na T80 — manifesto, módulo que não resolve,
    /// ciclo.
    ///
    /// O arquivo não se perde nessa passagem: ele entra na `message`, que é
    /// pública nos dois erros. Só que **apenas** quando há mais de um
    /// arquivo em jogo — num programa de arquivo único a mensagem tem de
    /// sair como sempre saiu, e o caminho que o usuário acabou de digitar
    /// na linha de comando não é informação nova.
    fn from(e: GrafoError) -> Self {
        match e {
            GrafoError::Lex {
                caminho,
                mut source,
                multi_modulo,
            } => {
                if multi_modulo {
                    source.message = format!("em '{}': {}", caminho.display(), source.message);
                }
                CompileError::Lex(source)
            }
            GrafoError::Parse {
                caminho,
                mut source,
                multi_modulo,
            } => {
                if multi_modulo {
                    source.message = format!("em '{}': {}", caminho.display(), source.message);
                }
                CompileError::Parse(source)
            }
            outro => CompileError::Grafo(outro),
        }
    }
}

/// Opções de compilação, espelhando a CLI (`main.rs`).
pub struct Options {
    /// Arquivo `.titan` de entrada.
    pub input: PathBuf,
    /// `--manifesto DIR|ARQUIVO` (T80): o `titan.toml` a usar. `None` faz o
    /// driver procurar um ao lado de `input` e, não achando, compilar o
    /// arquivo único de sempre.
    pub manifesto: Option<PathBuf>,
    /// Diretório onde `build/<nome>/` é criado. Default: diretório atual.
    pub out_dir: PathBuf,
    /// Para depois de gerar o Rust e imprimi-lo, sem invocar o cargo.
    pub emit_rust: bool,
    /// Mostra a invocação do cargo (como o `-v` do `titanc` original).
    pub verbose: bool,
    /// `--gpu` (Fase 6, ADR 0028): liga a feature `gpu` do `titan-data` no
    /// `Cargo.toml` gerado, para as agregações rodarem pelo executor OpenCL.
    /// Sem `import data` não tem efeito.
    pub gpu: bool,
    /// `--alvo rust|js|ambos` (T123): o executável, os módulos ES do cliente
    /// ou os dois, do mesmo programa.
    pub alvo: Alvo,
    /// `--node` (T123): o JavaScript roda no Node, e não no navegador — o
    /// que libera `import io` (para os testes e o oráculo Rust × JS).
    pub node: bool,
    /// `--emit-js`: imprime os módulos JS gerados, sem gravar nada.
    pub emit_js: bool,
    /// Compila o programa sem otimizar e aos pedaços, para recompilar em
    /// segundos (T189): o `titan servir` e o `titan testar`. As dependências
    /// continuam otimizadas, e são as mesmas do build de sempre.
    pub rapido: bool,
}

/// O que `titanc` produz (T123).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Alvo {
    /// O executável nativo, via `cargo build` (o de sempre).
    #[default]
    Rust,
    /// Só os módulos ES, em `build/<nome>/cliente/`.
    Js,
    /// Os dois.
    Ambos,
}

fn io_err(context: impl Into<String>) -> impl FnOnce(std::io::Error) -> CompileError {
    let context = context.into();
    move |source| CompileError::Io { context, source }
}

/// Uma dependência do `Cargo.toml` gerado: nome do crate, caminho absoluto e
/// features a ligar.
struct CrateDep {
    name: &'static str,
    path: PathBuf,
    features: Vec<&'static str>,
    /// `default-features = false` (o `titan-db`, que só leva os drivers
    /// pedidos).
    sem_padrao: bool,
}

/// `Cargo.toml` do projeto gerado: `[workspace]` vazio (para não ser anexado
/// ao workspace pai) e uma entrada `[dependencies]` por `deps`, cada uma por
/// caminho absoluto. `deps` sempre inclui `titan-runtime`, mais uma por
/// capability importada por algum módulo do programa (T43, T83) — programa
/// sem `import` não paga o build das capabilities que não usa.
///
/// `[lints]` cala o `nonstandard_style`: os nomes são os do programa Titan
/// (`Contador`, `FUSOS`), e a linguagem não impõe o estilo do Rust. O
/// `while_true` também: em Titan, o laço sem fim é o `while true`.
fn generate_cargo_toml(name: &str, deps: &[CrateDep]) -> String {
    let mut out = format!(
        "[workspace]\n\n[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
         [lints.rust]\nnonstandard_style = \"allow\"\nwhile_true = \"allow\"\n\n[dependencies]\n"
    );
    for dep in deps {
        let sem_padrao = if dep.sem_padrao { ", default-features = false" } else { "" };
        if dep.features.is_empty() {
            out.push_str(&format!("{} = {{ path = {:?}{sem_padrao} }}\n", dep.name, dep.path));
        } else {
            out.push_str(&format!(
                "{} = {{ path = {:?}{sem_padrao}, features = {:?} }}\n",
                dep.name, dep.path, dep.features
            ));
        }
    }
    if deps.iter().any(|dep| dep.name == "titan-data") {
        out.push('\n');
        out.push_str(patch_do_workspace());
    }
    out
}

/// Toolchain fixado do workspace (ADR 0027). O projeto gerado fica fora do
/// repositório (`--out` aponta para qualquer lugar), então o
/// `rust-toolchain.toml` da raiz não o alcança: o titanc grava uma cópia ao
/// lado do `Cargo.toml` gerado.
const RUST_TOOLCHAIN_TOML: &str = include_str!("../../../rust-toolchain.toml");

/// Seção `[patch.crates-io]` do `Cargo.toml` da raiz, até a próxima seção.
/// O Polars do fork depende dela (ADR 0027), e o `Cargo.toml` gerado declara
/// `[workspace]` próprio, então o patch precisa ser repetido nele. Ler do
/// manifesto da raiz mantém uma única fonte para o `rev`.
fn patch_do_workspace() -> &'static str {
    const WORKSPACE_TOML: &str = include_str!("../../../Cargo.toml");
    const CABECALHO: &str = "[patch.crates-io]";
    let Some(inicio) = WORKSPACE_TOML.find(CABECALHO) else {
        return "";
    };
    let resto = &WORKSPACE_TOML[inicio + CABECALHO.len()..];
    let fim = resto.find("\n[").map_or(resto.len(), |i| i + 1);
    &WORKSPACE_TOML[inicio..inicio + CABECALHO.len() + fim]
}

/// Caminho absoluto de um crate do workspace a partir do caminho relativo à
/// raiz do workspace (`Capability::crate_path`, ex. `crates/titan-data`).
/// `CARGO_MANIFEST_DIR` é `crates/titanc` em tempo de build, daí o `../..`
/// até a raiz.
fn workspace_crate_path(relative_to_root: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative_to_root)
}

/// Caminho absoluto de `crates/titan-runtime`.
fn runtime_crate_path() -> PathBuf {
    workspace_crate_path("crates/titan-runtime")
}

/// Monta a lista de dependências do `Cargo.toml` gerado: `titan-runtime`
/// sempre primeiro, mais uma por capability importada — pelo programa
/// principal **ou por qualquer módulo do grafo** (T83).
///
/// Um único crate Cargo por programa (decisão 5 da fase) tem uma
/// consequência direta aqui: o `Cargo.toml` é um só, então ele precisa
/// carregar a união das capabilities de todos os módulos. Olhar só o
/// principal — como até a T82 — deixaria `import texto` feito dentro de
/// `lexer.titan` sem o `titan-texto` no `Cargo.toml`, e o erro chegaria em
/// inglês, do `rustc`, sobre o `main.rs` gerado que o usuário não escreveu.
///
/// A união é por **capability**, não por módulo que a importa: dois módulos
/// com `import data` geram **uma** entrada, porque duas linhas iguais em
/// `[dependencies]` são um `Cargo.toml` inválido.
///
/// A ordem é determinística — os módulos vêm em ordem topológica do grafo e,
/// dentro de cada um, os `import` saem na ordem do fonte. O mesmo programa
/// gera sempre o mesmo `Cargo.toml`, e um programa de arquivo único gera
/// exatamente o que gerava antes da T83: um só módulo para percorrer, na
/// ordem de sempre.
/// O `titan-db` com só os drivers pedidos em `[web] bancos` (T150): sem as
/// features padrão, para que um projeto só com Postgres não compile o
/// SQLite. Sem a lista (arquivo único ou manifesto sem `[web]`), o SQLite.
/// As features saem na ordem de `BANCOS`, e não na do manifesto: o
/// `Cargo.toml` gerado não muda quando o autor reordena a lista.
fn dependencia_do_banco(name: &'static str, path: &str, bancos: &[String]) -> CrateDep {
    let features: Vec<&'static str> = if bancos.is_empty() {
        vec!["sqlite"]
    } else {
        crate::manifesto::BANCOS
            .iter()
            .copied()
            .filter(|b| bancos.iter().any(|x| x == b))
            .collect()
    };
    CrateDep {
        name,
        path: workspace_crate_path(path),
        features,
        sem_padrao: true,
    }
}

fn collect_deps(grafo: &Grafo) -> Vec<CrateDep> {
    let mut deps = vec![CrateDep {
        name: "titan-runtime",
        path: runtime_crate_path(),
        features: Vec::new(),
        sem_padrao: false,
    }];
    let mut vistas = std::collections::HashSet::new();
    for modulo in &grafo.modulos {
        for capability in checker::imported_capabilities(&modulo.programa) {
            // `decimal` (T146) mora no `titan-runtime`, que já está aí.
            // `web` e `sessao` (T160) moram no mesmo `titan-web`.
            if !vistas.insert(capability.crate_name) || capability.crate_name == "titan-runtime" {
                continue;
            }
            deps.push(CrateDep {
                name: capability.crate_name,
                path: workspace_crate_path(capability.crate_path),
                features: Vec::new(),
                sem_padrao: false,
            });
        }
    }
    deps
}

/// Monta o grafo de fontes do programa (T80): o manifesto explícito de
/// `--manifesto`, o `titan.toml` ao lado do arquivo de entrada, ou — não
/// havendo nenhum dos dois — o arquivo único de sempre.
fn resolver_grafo(opts: &Options) -> Result<Grafo, CompileError> {
    resolver_grafo_de(opts, false)
}

/// O grafo do programa e, no `titan testar` (T188), os módulos de `testes/`.
fn resolver_grafo_de(opts: &Options, com_testes: bool) -> Result<Grafo, CompileError> {
    let manifesto = grafo::localizar_manifesto(&opts.input, opts.manifesto.as_deref())?;
    if opts.verbose {
        match &manifesto {
            Some(m) => eprintln!(
                "titanc: manifesto '{}' ({} módulo(s) declarado(s))",
                m.diretorio.join(crate::manifesto::NOME_ARQUIVO).display(),
                m.modulos.len()
            ),
            None => eprintln!(
                "titanc: sem manifesto; compilando '{}' como arquivo único",
                opts.input.display()
            ),
        }
    }
    let mut grafo = match &manifesto {
        Some(m) if com_testes => grafo::resolver_com_testes(m)?,
        _ => grafo::resolver(&opts.input, manifesto.as_ref())?,
    };
    // T184: ao lado do titan.toml, ou do arquivo único.
    let raiz = grafo.raiz.clone().or_else(|| grafo.principal().caminho.parent().map(Path::to_path_buf));
    if let Some(raiz) = raiz {
        grafo.traducoes = traducoes::carrega(&raiz).map_err(CompileError::Check)?;
    }
    Ok(grafo)
}

/// As chaves de `traducoes/` que nenhum `t(...)` usa: a chave é sempre um
/// literal, então são sobras de uma página que mudou.
pub(crate) fn traducoes_sem_uso<'a>(grafo: &'a Grafo, checados: &[checker::CheckedProgram]) -> Vec<&'a str> {
    let usadas: std::collections::HashSet<&str> =
        checados.iter().flat_map(|c| &c.traducoes_usadas).map(|u| u.chave.as_str()).collect();
    grafo.traducoes.mensagens.keys().map(String::as_str).filter(|c| !usadas.contains(c)).collect()
}

fn avisa_traducoes_sem_uso(grafo: &Grafo, checados: &[checker::CheckedProgram]) {
    let sobram = traducoes_sem_uso(grafo, checados);
    if !sobram.is_empty() {
        let mostradas = sobram.iter().take(10).copied().collect::<Vec<_>>().join(", ");
        let resto = if sobram.len() > 10 { format!(" e mais {}", sobram.len() - 10) } else { String::new() };
        eprintln!("titanc: aviso: nenhum `t(...)` usa estas chaves de 'traducoes/': {mostradas}{resto}.");
    }
}

/// Um erro de checagem e o índice, no grafo, do módulo em que ele está.
pub(crate) type ErroNoModulo = (usize, CheckError);

/// O que a checagem do programa inteiro achou.
pub(crate) struct Checagem {
    /// Um por módulo, na ordem do grafo, também os que têm erro: o editor
    /// (T191) mostra os tipos de um arquivo pela metade.
    pub checados: Vec<checker::CheckedProgram>,
    pub erros: Vec<ErroNoModulo>,
    /// Os avisos (T76), que não impedem a compilação.
    pub avisos: Vec<ErroNoModulo>,
    /// O que cada módulo oferece aos outros.
    pub exports: checker::Exportacoes,
}

/// Checa todos os módulos do grafo, na ordem topológica, e devolve os
/// programas tipados na mesma ordem.
///
/// Os erros de todos os módulos saem **juntos**, e não só os do primeiro que
/// falha: quem acabou de escrever três módulos prefere a lista inteira a
/// três compilações seguidas. As mensagens vêm prefixadas pelo módulo,
/// porque `CheckError` carrega uma `Loc` sem saber de que arquivo ela é.
fn checar_grafo(grafo: &Grafo) -> Result<Vec<checker::CheckedProgram>, CompileError> {
    let Checagem { checados, erros, avisos, .. } = checa(grafo, None);
    // Os avisos precisam ser vistos: saem em stderr, para não se misturarem
    // ao Rust que `--emit-rust` manda para stdout.
    for (i, aviso) in &avisos {
        eprintln!(
            "titanc: aviso{} (linha {}, coluna {}): {}",
            prefixo_de_modulo(grafo, &grafo.modulos[*i]),
            aviso.loc.line,
            aviso.loc.col,
            aviso.message
        );
    }
    if erros.is_empty() {
        avisa_traducoes_sem_uso(grafo, &checados);
        Ok(checados)
    } else {
        Err(prefixados(erros, grafo))
    }
}

fn prefixados(erros: Vec<ErroNoModulo>, grafo: &Grafo) -> CompileError {
    CompileError::Check(erros.into_iter().map(|(i, erro)| prefixar(erro, grafo, &grafo.modulos[i])).collect())
}

/// A checagem do programa: cada módulo **uma vez**, e o que ele exporta entra
/// na tabela que os seguintes recebem — quando um módulo é checado, toda
/// dependência sua já deixou seus símbolos lá (T81). Depois, o que se confere
/// com todos os módulos à vista.
///
/// `falhas` é o que o editor (T191) já sabe que está pela metade.
pub(crate) fn checa(grafo: &Grafo, falhas: Option<&grafo::Falhas>) -> Checagem {
    let mut checados = Vec::with_capacity(grafo.modulos.len());
    let mut erros = Vec::new();
    let mut avisos = Vec::new();
    let mut exports = checker::Exportacoes::new();
    let vazio = crate::ast::Program::new();
    // Uma dependência com erro não exporta tudo, e os erros de quem a importa
    // encheriam a lista de "o módulo 'lexer' não tem 'x'": são consequência
    // do primeiro, não defeitos deste módulo. Calar quem depende de um módulo
    // quebrado deixa a lista com o que o usuário tem de consertar; os módulos
    // **independentes** seguem com os deles, que é o que faz valer a pena
    // reunir os erros.
    let mut quebrados: std::collections::HashSet<&str> =
        falhas.iter().flat_map(|f| &f.quebrados).map(String::as_str).collect();
    let tudo_lido = quebrados.is_empty();
    let de_antes = |i: usize| falhas.is_some_and(|f| f.de_antes.contains(&grafo.modulos[i].nome));

    for (indice, modulo) in grafo.modulos.iter().enumerate() {
        let contexto = if indice == grafo.principal {
            checker::Contexto::principal(exports.clone())
        } else if grafo.testes.contains(&modulo.nome) {
            checker::Contexto::de_teste(exports.clone())
        } else {
            checker::Contexto::importado(exports.clone())
        };
        let consequencia = quebrados.contains(modulo.nome.as_str())
            || modulo.dependencias.iter().any(|dependencia| quebrados.contains(dependencia.as_str()));
        // O compilador nem os checa; o editor mostra os tipos que eles têm.
        let programa = if consequencia && falhas.is_none() { &vazio } else { &modulo.programa };
        let (checado, exportado, do_modulo) = checker::check_tudo(programa, contexto);
        exports.insert(modulo.nome.clone(), exportado);
        if consequencia {
            quebrados.insert(&modulo.nome);
        } else if do_modulo.is_empty() {
            avisos.extend(checado.warnings.iter().map(|aviso| (indice, aviso.clone())));
        } else {
            quebrados.insert(&modulo.nome);
            erros.extend(do_modulo.into_iter().map(|erro| (indice, erro)));
        }
        checados.push(checado);
    }

    if erros.is_empty() && tudo_lido {
        erros = confere_o_programa(grafo, &checados, falhas.is_none_or(|f| !f.nas_traducoes));
    }
    erros.retain(|(i, _)| !de_antes(*i));
    avisos.retain(|(i, _)| !de_antes(*i));
    Checagem { checados, erros, avisos, exports }
}

/// O que só se confere com todos os módulos checados. Sem as `traducoes`
/// lidas, os `t(...)` ficam para depois.
fn confere_o_programa(grafo: &Grafo, checados: &[checker::CheckedProgram], traducoes: bool) -> Vec<ErroNoModulo> {
    if let Some(nome) = &grafo.sementes
        && let Some(i) = grafo.modulos.iter().position(|m| &m.nome == nome)
        && let Some(erro) = confere_sementes(&checados[i].program, &checados[grafo.principal].program)
    {
        return vec![(i, erro)];
    }

    // T158: os `rota(...)` de todos os módulos, contra as rotas do
    // principal, que é checado por último.
    let mut erros = Vec::new();
    let rotas = codegen::rotas_de(&checados[grafo.principal].program);
    let tarefas = codegen::tarefas_de(&checados[grafo.principal].program);
    if let Some(erro) = confere_banco_das_tarefas(grafo, checados) {
        erros.push((grafo.principal, erro));
    }
    // T163: e as partes dos `<form acao>`, contra o record de cada rota.
    let nomes: Vec<&str> = grafo.modulos.iter().map(|m| m.nome.as_str()).collect();
    let records = checker::RecordsDoPrograma::de(checados, &nomes);
    for (i, checado) in checados.iter().enumerate() {
        let textos = if traducoes { checado.traducoes_usadas.as_slice() } else { &[] };
        let do_modulo = checker::confere_usos_de_rota(&checado.rotas_usadas, rotas)
            .into_iter()
            .chain(checker::confere_usos_de_tarefa(&checado.tarefas_usadas, tarefas))
            .chain(checker::confere_usos_de_traducao(textos, &grafo.traducoes))
            .chain(checker::confere_formularios(&checado.formularios_usados, rotas, &records));
        erros.extend(do_modulo.map(|erro| (i, erro)));
    }
    if erros.is_empty() {
        erros.extend(confere_formata(grafo));
        erros.extend(confere_oidc(grafo, checados));
        erros.extend(confere_d1(grafo, checados));
        erros.extend(confere_limite_de_envio(grafo, checados));
    }
    erros
}

/// A posição do `import nome` e o índice do módulo dele.
fn onde_importa(grafo: &Grafo, nome: &str) -> Option<(crate::ast::Loc, usize)> {
    grafo.modulos.iter().enumerate().find_map(|(i, m)| {
        m.programa.iter().find_map(|top| match top {
            crate::ast::TopLevel::TopLevelImport { loc, modname, .. } if modname == nome => Some((*loc, i)),
            _ => None,
        })
    })
}

/// Os provedores do `oidc` (T185) moram no titan.toml.
fn confere_oidc(grafo: &Grafo, checados: &[checker::CheckedProgram]) -> Vec<ErroNoModulo> {
    if grafo.oidc.is_empty() {
        let Some((loc, m)) = onde_importa(grafo, "oidc") else {
            return Vec::new();
        };
        let message = "a capability 'oidc' precisa de um provedor: declare um no titan.toml, como \
                       [web.oidc.empresa] com `emissor = \"https://conta.exemplo.com/realms/loja\"` e `cliente = \"site\"`."
            .to_string();
        return vec![(m, CheckError { loc, message })];
    }
    let nomes: Vec<String> = grafo.oidc.iter().map(|p| format!("'{}'", p.nome)).collect();
    let mut erros = Vec::new();
    for (i, checado) in checados.iter().enumerate() {
        for (loc, nome) in &checado.provedores_usados {
            if !grafo.oidc.iter().any(|p| p.nome == *nome) {
                let message = format!(
                    "o provedor '{nome}' não está no titan.toml ([web.oidc.{nome}]); os declarados são: {}.",
                    nomes.join(", ")
                );
                erros.push((i, CheckError { loc: *loc, message }));
            }
        }
    }
    erros
}

/// O `formata` (T184) sabe escrever em alguns idiomas só.
fn confere_formata(grafo: &Grafo) -> Option<ErroNoModulo> {
    let mensagem = checker::formata_nao_conhece(&grafo.traducoes)?;
    let (loc, m) = onde_importa(grafo, "formata")?;
    Some((m, CheckError { loc, message: mensagem }))
}

/// A fila das `tarefas` (T178) é uma tabela: o programa precisa de um banco.
fn confere_banco_das_tarefas(grafo: &Grafo, checados: &[checker::CheckedProgram]) -> Option<CheckError> {
    let loc = checados[grafo.principal].program.iter().find_map(|top| match top {
        checker::TypedTopLevel::Tarefas { loc, .. } => Some(*loc),
        _ => None,
    })?;
    let tem_modelo =
        checados.iter().any(|c| c.program.iter().any(|t| matches!(t, checker::TypedTopLevel::Modelo { .. })));
    (!tem_modelo && grafo.bancos.is_empty()).then(|| CheckError {
        loc,
        message: "'tarefas' guarda a fila no banco, e este programa não tem um: declare um `modelo`, ou \
                  `bancos = [\"sqlite\"]` na seção [web] do titan.toml."
            .to_string(),
    })
}

/// O limite de envio padrão (T175), o `LIMITE_DE_ENVIO_PADRAO` do
/// `titan-web`.
const LIMITE_DE_ENVIO_PADRAO: u64 = 20 * 1024 * 1024;

/// Um `tamanho_maximo` acima do limite de envio do programa nunca seria
/// alcançado: o servidor responde 413 antes de olhar a regra (T175).
fn confere_limite_de_envio(grafo: &Grafo, checados: &[checker::CheckedProgram]) -> Vec<ErroNoModulo> {
    let limite = grafo.limite_de_envio.unwrap_or(LIMITE_DE_ENVIO_PADRAO);
    let recebidos: std::collections::HashSet<&str> = codegen::rotas_de(&checados[grafo.principal].program)
        .unwrap_or_default()
        .iter()
        .filter(|r| r.envio)
        .flat_map(|r| &r.parametros)
        .filter_map(|p| match &p.ty {
            crate::types::Type::Record { name, .. } if p.origem == checker::Origem::Corpo => Some(name.as_str()),
            _ => None,
        })
        .collect();
    let mut erros = Vec::new();
    for (i, checado) in checados.iter().enumerate() {
        for top in &checado.program {
            let checker::TypedTopLevel::Record { name, fields, regras, .. } = top else {
                continue;
            };
            if !recebidos.contains(name.as_str()) {
                continue;
            }
            for ((campo, _), regras) in fields.iter().zip(regras) {
                for regra in regras {
                    let crate::ast::Regra::TamanhoMaximo { loc, escrito } = regra else {
                        continue;
                    };
                    if crate::regras::bytes_do_tamanho(escrito).is_none_or(|b| b <= limite) {
                        continue;
                    }
                    erros.push((
                        i,
                        CheckError {
                            loc: *loc,
                            message: format!(
                                "o 'tamanho_maximo' do campo '{campo}' de '{name}' ({escrito}) passa do \
                                 limite de envio do programa ({}): aumente o `limite_de_envio` de [web] \
                                 no titan.toml, como `limite_de_envio = \"50 MB\"`, ou diminua a regra.",
                                crate::regras::tamanho_legivel(limite)
                            ),
                        },
                    ));
                }
            }
        }
    }
    erros
}

/// A regra D1 (T163): alteração só por página do servidor. Uma `tela` cujo
/// controlador escreve no banco é erro, mesmo com `permite escrita`; e um
/// `<form acao>` para uma rota de alteração dentro de um componente que o
/// navegador monta (uma tela, uma ilha, ou o que elas desenham) também.
fn confere_d1(grafo: &Grafo, checados: &[checker::CheckedProgram]) -> Vec<ErroNoModulo> {
    let mut erros = Vec::new();
    let Some(rotas) = codegen::rotas_de(&checados[grafo.principal].program) else {
        return erros;
    };
    for rota in rotas.iter().filter(|r| r.tela && r.escreve) {
        erros.push((
            grafo.principal,
            CheckError {
                loc: rota.loc,
                message: format!(
                    "a rota '{}' ({} {}) é `como tela`, e o controlador escreve no banco: uma tela \
                     roda no navegador, e alteração só vai por uma página do servidor (D1). Tire o \
                     `como tela`, ou deixe a escrita para a rota que recebe o formulário.",
                    rota.nome,
                    rota.metodo.http(),
                    rota.caminho
                ),
            },
        ));
    }
    let Some(raizes) = raizes_do_cliente(grafo, rotas) else {
        return erros;
    };
    let modulos = modulos_da_fatia(grafo, checados);
    let fatia = crate::js::fatia::fatiar(&modulos, &raizes);
    for (i, programa) in &fatia {
        for uso in &checados[*i].formularios_usados {
            if uso.parte != checker::ParteDoFormulario::Abre
                || uso.celula.get().is_none_or(|r| r.metodo == "GET")
            {
                continue;
            }
            let instancia = crate::ast::Componente::nome_da_instancia(&uso.componente);
            let no_cliente = programa.iter().any(|top| {
                matches!(top, checker::TypedTopLevel::Method { record, name, .. }
                    if *record == instancia && name == "titan_visao")
            });
            if no_cliente {
                erros.push((
                    *i,
                    CheckError {
                        loc: uso.loc,
                        message: format!(
                            "o formulário de '{}' altera dados, e o componente '{}' roda no navegador \
                             (é uma tela, uma ilha, ou uma delas o desenha): alteração só vai por \
                             uma página do servidor (D1), que leva o token CSRF e volta com os \
                             erros. Ponha o formulário numa página sem `como tela`.",
                            uso.rota, uso.componente
                        ),
                    },
                ));
            }
        }
    }
    erros
}

/// Os records dos `<form acao>` de alteração (T164), como `modulo:Record`.
fn registros_dos_formularios(checados: &[checker::CheckedProgram]) -> Vec<String> {
    let mut registros: Vec<String> = checados
        .iter()
        .flat_map(|c| &c.formularios_usados)
        .filter(|u| u.parte == checker::ParteDoFormulario::Abre)
        .filter_map(|u| u.celula.get().map(|r| r.registro.clone()))
        .filter(|r| !r.is_empty())
        .collect();
    registros.sort();
    registros.dedup();
    registros
}

/// As raízes do cliente (T139, T140): os componentes das telas e as ilhas
/// de todos os templates. `None` se não há nenhuma.
fn raizes_do_cliente(grafo: &Grafo, rotas: &[checker::RotaChecada]) -> Option<Vec<crate::js::fatia::Raiz>> {
    use crate::js::fatia::Raiz;
    let principal = &grafo.modulos[grafo.principal].nome;
    let mut raizes: Vec<Raiz> = rotas
        .iter()
        .filter(|r| r.tela)
        .filter_map(|r| match &r.retorno {
            checker::RetornoDeRota::Componente {
                tipo: crate::types::Type::Record { name, .. },
                render,
                ..
            } => Some(Raiz {
                modulo: render.modulo.clone().unwrap_or_else(|| principal.clone()),
                componente: name.clone(),
            }),
            _ => None,
        })
        .collect();
    // As ilhas (T140), de qualquer template de qualquer módulo.
    raizes.extend(grafo.modulos.iter().flat_map(|m| &m.usos).filter(|u| u.ilha).map(|u| Raiz {
        modulo: u.modulo.clone(),
        componente: u.nome.clone(),
    }));
    if raizes.is_empty() {
        return None;
    }
    raizes.sort();
    raizes.dedup();
    Some(raizes)
}

fn modulos_da_fatia<'a>(
    grafo: &'a Grafo,
    checados: &'a [checker::CheckedProgram],
) -> Vec<crate::js::fatia::ModuloDaFatia<'a>> {
    grafo
        .modulos
        .iter()
        .zip(checados)
        .map(|(m, c)| crate::js::fatia::ModuloDaFatia {
            nome: &m.nome,
            programa: &c.program,
            dependencias: &m.dependencias,
        })
        .collect()
}

/// `" em 'lexer'"` num programa multi-módulo, e nada num arquivo único —
/// dizer "em 'hello'" de um programa que só tem um arquivo seria ruído, e
/// mudaria a saída que a T80 precisa preservar byte-a-byte.
fn prefixo_de_modulo(grafo: &Grafo, modulo: &grafo::Modulo) -> String {
    if grafo.arquivo_unico() {
        String::new()
    } else {
        format!(" em '{}'", grafo.nome_visivel(modulo))
    }
}

/// O módulo de `[web] sementes` (T154) tem a `function semear()`, sem
/// parâmetros e sem retorno, e o programa é um servidor.
fn confere_sementes(sementes: &checker::TypedProgram, principal: &checker::TypedProgram) -> Option<CheckError> {
    let semear = sementes.iter().find_map(|t| match t {
        checker::TypedTopLevel::Func { loc, islocal, name, params, rettypes, .. } if name == "semear" => {
            // Sem retorno, o tipo é `nil` (`parser.lua`).
            Some((*loc, *islocal, params.is_empty() && matches!(rettypes.as_slice(), [] | [crate::types::Type::Nil])))
        }
        _ => None,
    });
    let erro = |loc, message: &str| Some(CheckError { message: message.to_string(), loc });
    match semear {
        _ if codegen::rotas_de(principal).is_none() => erro(
            crate::ast::Loc { line: 1, col: 1 },
            "as sementes são do servidor (um programa com `rotas`), e rodam com `./app semear`: \
             tire `sementes` de [web] no titan.toml, ou chame o código delas da `main`.",
        ),
        None => erro(
            crate::ast::Loc { line: 1, col: 1 },
            "o arquivo de sementes precisa declarar `function semear()`, sem parâmetros e sem retorno: \
             é ela que `./app semear` roda.",
        ),
        Some((loc, true, _)) => erro(loc, "a `semear` das sementes não pode ser `local`: `./app semear` a chama de fora do módulo."),
        Some((loc, _, false)) => {
            erro(loc, "a `semear` das sementes é `function semear()`, sem parâmetros e sem retorno.")
        }
        Some(_) => None,
    }
}

/// Os testes do programa (T188), e os que não servem de teste: cada `function teste_x()` dos módulos de
/// `testes/`, na ordem dos arquivos. Um arquivo sem nenhuma é só apoio.
pub(crate) fn testes_do_programa(
    grafo: &Grafo,
    checados: &[checker::CheckedProgram],
) -> (Vec<codegen::TesteDoPrograma>, Vec<ErroNoModulo>) {
    let mut testes = Vec::new();
    let mut erros = Vec::new();
    for nome in &grafo.testes {
        let i = grafo.modulos.iter().position(|m| &m.nome == nome).expect("os módulos de testes/ estão no grafo");
        for top in &checados[i].program {
            let checker::TypedTopLevel::Func { loc, islocal, name, params, rettypes, .. } = top else {
                continue;
            };
            if !name.starts_with("teste_") {
                continue;
            }
            let mensagem = if *islocal {
                format!("o teste '{name}' não pode ser `local`: o `titan testar` o chama de fora do módulo.")
            } else if !params.is_empty() || !matches!(rettypes.as_slice(), [] | [crate::types::Type::Nil]) {
                format!(
                    "um teste não recebe nem devolve nada: `function {name}()`. Para uma função de apoio, use \
                     um nome que não comece por `teste_`."
                )
            } else {
                testes.push(codegen::TesteDoPrograma { modulo: nome.clone(), nome: name.clone(), linha: loc.line });
                continue;
            };
            erros.push((i, CheckError { message: mensagem, loc: *loc }));
        }
    }
    (testes, erros)
}

/// Prefixa a mensagem de um erro de checagem com o módulo de origem,
/// preservando a `Loc` — que segue apontando para a linha dentro do arquivo
/// daquele módulo.
fn prefixar(mut erro: CheckError, grafo: &Grafo, modulo: &grafo::Modulo) -> CheckError {
    // Uma expressão de template (T136): a posição volta a ser a do `.html`,
    // e o caminho dele entra na mensagem, com ou sem manifesto.
    if let Some((k, real)) = crate::visao::posicao_no_template(erro.loc)
        && let Some(caminho) = modulo.templates.get(k)
    {
        erro.loc = real;
        erro.message = format!(
            "em '{}': {}",
            caminho.display(),
            crate::visao::traduz_mensagem(&erro.message)
        );
        return erro;
    }
    if !grafo.arquivo_unico() {
        erro.message = format!("em '{}': {}", grafo.nome_visivel(modulo), erro.message);
    }
    erro
}

/// Emite o `main.rs` do programa a partir do grafo checado (T82).
///
/// O arquivo único vai por [`codegen::generate`], e é a única forma de o
/// byte-a-byte exigido pela T80 continuar valendo: sem `mod`, sem
/// qualificação de tipo e com o shim chamando `titan_main` na raiz, como
/// sempre. O programa com manifesto vai por [`codegen::generate_modulos`],
/// que põe um `mod` por módulo Titan no mesmo arquivo (decisão 5 da fase).
///
/// **Todo módulo do grafo entra**, inclusive o declarado no manifesto e
/// nunca importado por ninguém — um vértice isolado, que o grafo (T80)
/// aceita de propósito. Emitir um `mod` que nada chama custa o tempo do
/// rustc compilá-lo, e é o preço de o manifesto ser a fonte da verdade
/// sobre o que faz parte do programa; podá-lo aqui faria o compilador
/// discordar em silêncio do que o usuário declarou.
fn emitir(
    grafo: &Grafo,
    checados: &[checker::CheckedProgram],
    testes: &[codegen::TesteDoPrograma],
) -> Result<String, CodegenError> {
    // Também no arquivo único, que não tem `[web]`: o que o programa importa
    // muda o que o servidor confere ao subir (T176, T177).
    let importa = |nome: &str| {
        grafo.modulos.iter().any(|m| checker::imported_capabilities(&m.programa).iter().any(|c| c.titan_name == nome))
    };
    let opcoes = codegen::OpcoesDoServidor {
        sementes: grafo.sementes.as_deref(),
        limite_de_envio: grafo.limite_de_envio,
        arquivos: importa("arquivos"),
        email: importa("email"),
        // Sem um segundo idioma, a resposta é sempre o pt-BR.
        oidc: if importa("oidc") { &grafo.oidc } else { &[] },
        idiomas: if grafo.traducoes.idiomas.len() > 1 { &grafo.traducoes.idiomas } else { &[] },
        testes,
    };
    if grafo.arquivo_unico() {
        return codegen::generate_nomeado(
            &checados[grafo.principal].program,
            &grafo.modulos[grafo.principal].nome,
            opcoes,
        );
    }
    let modulos: Vec<codegen::Modulo<'_>> = grafo
        .modulos
        .iter()
        .zip(checados)
        .map(|(modulo, checado)| codegen::Modulo {
            nome: &modulo.nome,
            programa: &checado.program,
        })
        .collect();
    codegen::generate_modulos(&modulos, grafo.principal, opcoes)
}

/// Gera os módulos ES do programa (T123): um por módulo do grafo, na
/// mesma ordem.
fn emitir_js(
    grafo: &Grafo,
    checados: &[checker::CheckedProgram],
    plataforma: crate::js::Plataforma,
) -> Result<Vec<crate::js::ArquivoJs>, CompileError> {
    let modulos: Vec<crate::js::ModuloJs<'_>> = grafo
        .modulos
        .iter()
        .zip(checados)
        .map(|(modulo, checado)| crate::js::ModuloJs {
            nome: &modulo.nome,
            programa: &checado.program,
            capabilities: checker::imported_capabilities(&modulo.programa)
                .iter()
                .map(|c| c.titan_name.to_string())
                .collect(),
        })
        .collect();
    crate::js::gerar_modulos(&modulos, grafo.principal, plataforma).map_err(CompileError::Js)
}

/// O cliente de um servidor (T139, T140): a fatia do programa que os
/// componentes das telas e das ilhas alcançam ([`crate::js::fatia`]), em
/// módulos ES para o navegador. `None` se não é servidor, ou se não há tela
/// nem ilha.
fn emitir_cliente(
    grafo: &Grafo,
    checados: &[checker::CheckedProgram],
) -> Result<Option<Vec<crate::js::ArquivoJs>>, CompileError> {
    let Some(rotas) = codegen::rotas_de(&checados[grafo.principal].program) else {
        return Ok(None);
    };
    let mut raizes = raizes_do_cliente(grafo, rotas).unwrap_or_default();
    // T164: os módulos dos records dos formulários, para o `formulario.js`.
    raizes.extend(registros_dos_formularios(checados).into_iter().map(|registro| crate::js::fatia::Raiz {
        modulo: registro.split(':').next().unwrap_or_default().to_string(),
        componente: String::new(),
    }));
    if raizes.is_empty() {
        return Ok(None);
    }
    raizes.sort();
    raizes.dedup();
    let modulos = modulos_da_fatia(grafo, checados);
    let fatia = crate::js::fatia::fatiar(&modulos, &raizes);
    let js: Vec<crate::js::ModuloJs<'_>> = fatia
        .iter()
        .map(|(i, programa)| crate::js::ModuloJs {
            nome: &grafo.modulos[*i].nome,
            programa,
            capabilities: Vec::new(),
        })
        .collect();
    crate::js::gerar_cliente(&js).map(Some).map_err(|e| {
        CompileError::Js(crate::js::ErroJs {
            mensagem: format!(
                "o cliente das telas (o que os componentes de `como tela` usam no navegador):\n{}",
                e.mensagem
            ),
        })
    })
}

/// Os arquivos do cliente das telas, com o caminho em que o servidor os
/// serve (relativo a `/_titan/`): os módulos gerados e o runtime do
/// navegador (sem o `io.js`, que é só do Node).
fn arquivos_do_cliente(modulos: &[crate::js::ArquivoJs]) -> Vec<(String, String)> {
    let mut arquivos: Vec<(String, String)> = titan_cliente::ARQUIVOS
        .iter()
        .filter(|(nome, _)| *nome != "io.js")
        .map(|(nome, texto)| (format!("titan/{nome}"), texto.to_string()))
        .collect();
    arquivos.extend(modulos.iter().map(|a| (a.caminho.clone(), a.conteudo.clone())));
    arquivos
}

/// O `TITAN_CLIENTE` que o servidor gerado serve (T139–T142): os arquivos
/// do `dist/` (com `include_str!` dos que [`gravar_cliente`] grava ao lado),
/// a cabeça das páginas, o hash do importmap, as pré-cargas das telas e o
/// `publico/` (com `include_bytes!` do próprio arquivo do projeto).
fn tabela_do_cliente(dist: &crate::dist::Dist, publico: &[ArquivoPublico]) -> String {
    let mut out = String::from(
        "\n/// O cliente (T139–T142): os módulos ES, o runtime do navegador e o CSS\n\
         /// dos componentes, servidos em `/_titan/`, e o `publico/`.\n\
         pub static TITAN_CLIENTE: titan_web::Cliente = titan_web::Cliente {\n    arquivos: &[\n",
    );
    for a in &dist.arquivos {
        out.push_str(&format!(
            "        ({:?}, {:?}, include_str!({:?})),\n",
            a.nome,
            a.versao,
            format!("../cliente/dist/{}", a.versao)
        ));
    }
    out.push_str(&format!(
        "    ],\n    cabeca: {:?},\n    script_inline: {:?},\n    formulario: {:?},\n    telas: &[\n",
        dist.cabeca, dist.script_inline, dist.formulario
    ));
    for (modulo, html) in &dist.telas {
        out.push_str(&format!("        ({modulo:?}, {html:?}),\n"));
    }
    out.push_str("    ],\n    publico: &[\n");
    for p in publico {
        out.push_str(&format!(
            "        ({:?}, {:?}, include_bytes!({:?})),\n",
            p.caminho,
            p.etag,
            p.arquivo.display().to_string()
        ));
    }
    out.push_str("    ],\n};\n");
    out
}

/// O CSS de todos os componentes com `estilo` (T141), num arquivo só.
/// `None` se nenhum componente tem `estilo`.
fn estilo_do_cliente(grafo: &Grafo) -> Option<(String, String)> {
    let partes: Vec<&str> = grafo.modulos.iter().flat_map(|m| &m.estilos).map(String::as_str).collect();
    (!partes.is_empty()).then(|| ("estilo.css".to_string(), partes.join("\n") + "\n"))
}

/// As rotas `como tela`, para o manifesto e as pré-cargas (T142).
fn telas_do_dist(grafo: &Grafo, checados: &[checker::CheckedProgram]) -> Vec<crate::dist::Tela> {
    let principal = &grafo.modulos[grafo.principal].nome;
    codegen::rotas_de(&checados[grafo.principal].program)
        .unwrap_or_default()
        .iter()
        .filter(|r| r.tela)
        .filter_map(|r| match &r.retorno {
            checker::RetornoDeRota::Componente { tipo: crate::types::Type::Record { name, .. }, render, .. } => {
                Some(crate::dist::Tela {
                    metodo: r.metodo,
                    caminho: r.caminho.clone(),
                    modulo: format!("{}.js", render.modulo.as_deref().unwrap_or(principal)),
                    componente: name.clone(),
                })
            }
            _ => None,
        })
        .collect()
}

/// Um arquivo de `publico/` (T142): o caminho servido (relativo a
/// `/publico/`), o arquivo no projeto e a ETag (hash do conteúdo).
struct ArquivoPublico {
    caminho: String,
    arquivo: PathBuf,
    etag: String,
}

/// Os arquivos de `publico/`, ao lado do `titan.toml`, em ordem. Sem os
/// ocultos (`.algo`) e sem links simbólicos, que poderiam apontar para fora
/// do projeto.
fn ler_publico(grafo: &Grafo) -> Result<Vec<ArquivoPublico>, CompileError> {
    let Some(raiz) = &grafo.raiz else { return Ok(Vec::new()) };
    let base = raiz.join("publico");
    let mut saida = Vec::new();
    let mut pendentes = vec![base.clone()];
    while let Some(dir) = pendentes.pop() {
        let Ok(entradas) = std::fs::read_dir(&dir) else { continue };
        for entrada in entradas {
            let entrada = entrada.map_err(io_err(format!("não foi possível ler '{}'", dir.display())))?;
            let caminho = entrada.path();
            let nome = entrada.file_name();
            if nome.to_string_lossy().starts_with('.') {
                continue;
            }
            let tipo = entrada.file_type().map_err(io_err(format!("não foi possível ler '{}'", caminho.display())))?;
            if tipo.is_dir() {
                pendentes.push(caminho);
            } else if tipo.is_file() {
                let relativo = caminho.strip_prefix(&base).expect("dentro de publico/");
                let partes: Option<Vec<&str>> = relativo.components().map(|c| c.as_os_str().to_str()).collect();
                let Some(servido) = partes.map(|p| p.join("/")) else {
                    return Err(CompileError::Io {
                        context: format!("o nome do arquivo '{}' de publico/ não é UTF-8", caminho.display()),
                        source: std::io::Error::other("nome inválido"),
                    });
                };
                let conteudo = std::fs::read(&caminho)
                    .map_err(io_err(format!("não foi possível ler '{}'", caminho.display())))?;
                let arquivo = std::fs::canonicalize(&caminho).unwrap_or(caminho);
                saida.push(ArquivoPublico {
                    caminho: servido,
                    arquivo,
                    etag: crate::dist::hash_curto(&conteudo),
                });
            }
        }
    }
    saida.sort_by(|a, b| a.caminho.cmp(&b.caminho));
    Ok(saida)
}

/// Grava o cliente em `build/<nome>/cliente/`, refeito do zero a cada
/// build: o JS legível em `src/` e o de produção em `dist/` (minificado, com
/// hash no nome, e o `manifesto.json`).
fn gravar_cliente(
    opts: &Options,
    grafo: &Grafo,
    fontes: &[(String, String)],
    dist: &crate::dist::Dist,
) -> Result<(), CompileError> {
    let cliente = opts.out_dir.join("build").join(&grafo.nome).join("cliente");
    let grava = |dir: &Path, arquivos: Vec<(&str, &str)>| -> Result<(), CompileError> {
        if dir.exists() {
            std::fs::remove_dir_all(dir)
                .map_err(io_err(format!("não foi possível limpar o diretório '{}'", dir.display())))?;
        }
        std::fs::create_dir_all(dir)
            .map_err(io_err(format!("não foi possível criar o diretório '{}'", dir.display())))?;
        for (caminho, conteudo) in arquivos {
            let destino = dir.join(caminho);
            if let Some(pai) = destino.parent() {
                std::fs::create_dir_all(pai)
                    .map_err(io_err(format!("não foi possível criar o diretório '{}'", pai.display())))?;
            }
            std::fs::write(&destino, conteudo)
                .map_err(io_err(format!("não foi possível escrever o arquivo do cliente '{caminho}'")))?;
        }
        Ok(())
    };
    grava(&cliente.join("src"), fontes.iter().map(|(n, c)| (n.as_str(), c.as_str())).collect())?;
    let mut producao: Vec<(&str, &str)> =
        dist.arquivos.iter().map(|a| (a.versao.as_str(), a.conteudo.as_str())).collect();
    producao.push(("manifesto.json", dist.manifesto.as_str()));
    grava(&cliente.join("dist"), producao)
}

/// Grava o cliente em `build/<nome>/cliente/`: os módulos em `src/`, o
/// runtime em `src/titan/` e um `package.json` que marca os `.js` como
/// módulos ES. O `src/` é refeito do zero, para não sobrar módulo de uma
/// build anterior. Devolve o caminho do módulo principal.
fn gravar_js(
    opts: &Options,
    grafo: &Grafo,
    arquivos: &[crate::js::ArquivoJs],
) -> Result<PathBuf, CompileError> {
    let cliente = opts.out_dir.join("build").join(&grafo.nome).join("cliente");
    let src = cliente.join("src");
    if src.exists() {
        std::fs::remove_dir_all(&src).map_err(io_err(format!(
            "não foi possível limpar o diretório '{}'",
            src.display()
        )))?;
    }
    let runtime = src.join("titan");
    std::fs::create_dir_all(&runtime).map_err(io_err(format!(
        "não foi possível criar o diretório '{}'",
        runtime.display()
    )))?;
    for (nome, texto) in titan_cliente::ARQUIVOS {
        // O `io.js` importa `node:fs`: no build do navegador ele não vai,
        // e nenhum módulo o importa (a capability é recusada antes).
        if *nome == "io.js" && !opts.node {
            continue;
        }
        std::fs::write(runtime.join(nome), texto).map_err(io_err(format!(
            "não foi possível escrever o runtime JS '{nome}'"
        )))?;
    }
    for arquivo in arquivos {
        std::fs::write(src.join(&arquivo.caminho), &arquivo.conteudo).map_err(io_err(format!(
            "não foi possível escrever o módulo JS '{}'",
            arquivo.caminho
        )))?;
    }
    let principal = format!("src/{}.js", grafo.principal().nome);
    let package = format!(
        "{{\n  \"name\": {:?},\n  \"private\": true,\n  \"type\": \"module\",\n  \"main\": {:?}\n}}\n",
        grafo.nome, principal
    );
    std::fs::write(cliente.join("package.json"), package).map_err(io_err(
        "não foi possível escrever o package.json do cliente".to_string(),
    ))?;
    Ok(cliente.join(principal))
}

/// Executa o pipeline completo. Devolve o caminho do executável final (ou,
/// com `--alvo js`, o do módulo JS principal).
/// A tabela de rotas do programa (T132, `titan rotas`): só checa, sem
/// gerar nem compilar Rust. `None` se o programa não tem `rotas`.
pub fn tabela_de_rotas(opts: &Options) -> Result<Option<String>, CompileError> {
    let grafo = resolver_grafo(opts)?;
    let checados = checar_grafo(&grafo)?;
    Ok(codegen::rotas_de(&checados[grafo.principal].program).map(codegen::tabela_de_rotas))
}

/// A `TITAN_MIGRACOES` do binário: os arquivos de `migracoes/` do projeto
/// (nenhum num arquivo único), lidos e conferidos pelo replay.
fn migracoes_do_binario(grafo: &Grafo) -> Result<String, CompileError> {
    let arquivos = match &grafo.raiz {
        Some(raiz) => crate::migracoes::le_da_pasta(raiz).map_err(CompileError::Migracao)?,
        None => Vec::new(),
    };
    titan_esquema::le_migracoes(arquivos.iter().map(|(n, t)| (n.as_str(), t.as_str())))
        .map_err(|e| CompileError::Migracao(format!("{}/: {e}", crate::migracoes::PASTA)))?;
    Ok(crate::migracoes::tabela_de_migracoes(&arquivos))
}

/// O esquema que os modelos do projeto pedem, com os `padrao` dos campos
/// (T153): o que `titan migracao criar` compara com o replay de
/// `migracoes/`.
pub fn esquema_do_projeto(
    opts: &Options,
) -> Result<(titan_esquema::Esquema, titan_esquema::Padroes), CompileError> {
    let grafo = resolver_grafo(opts)?;
    let checados = checar_grafo(&grafo)?;
    let modulos: Vec<(&str, &checker::TypedProgram)> =
        grafo.modulos.iter().zip(&checados).map(|(m, c)| (m.nome.as_str(), &c.program)).collect();
    crate::migracoes::esquema_dos_modelos(&modulos).map_err(CompileError::Migracao)
}

/// O que o programa declara (T190), depois de conferido inteiro: os
/// geradores só mexem num projeto que compila.
pub fn inventario(opts: &Options) -> Result<crate::inventario::Inventario, CompileError> {
    let grafo = resolver_grafo(opts)?;
    checar_grafo(&grafo)?;
    let lidos: Vec<crate::admin::Lido> = grafo.modulos.iter().map(|m| (m.nome.as_str(), &m.programa)).collect();
    Ok(crate::inventario::le(&lidos, grafo.principal))
}

/// O que o programa pede do lugar em que roda (T194).
pub fn necessidades(opts: &Options) -> Result<crate::inventario::Necessidades, CompileError> {
    let grafo = resolver_grafo(opts)?;
    let checados = checar_grafo(&grafo)?;
    let programas: Vec<&checker::TypedProgram> = checados.iter().map(|c| &c.program).collect();
    let principal = programas[grafo.principal];
    let rotas = codegen::rotas_de(principal);
    let tem = |tipo: crate::ast::TipoDeRotas| rotas.is_some_and(|r| r.iter().any(|r| r.tipo == tipo));
    let importa = |nome: &str| {
        grafo.modulos.iter().any(|m| checker::imported_capabilities(&m.programa).iter().any(|c| c.titan_name == nome))
    };
    let hora_marcada =
        codegen::tarefas_de(principal).iter().any(|t| matches!(t.quando, crate::ast::QuandoRoda::TodoDia(..)));
    Ok(crate::inventario::Necessidades {
        nome: grafo.nome.clone(),
        servidor: rotas.is_some(),
        api: tem(crate::ast::TipoDeRotas::Api),
        banco: codegen::usa_banco(&programas),
        bancos: grafo.bancos.clone(),
        sementes: grafo.sementes.is_some(),
        arquivos: importa("arquivos"),
        email: importa("email"),
        url: codegen::usa_url(&programas),
        // As `rotas web` têm o CSRF e a sessão.
        segredo: tem(crate::ast::TipoDeRotas::Web) || importa("sessao") || importa("token"),
        hora_marcada,
        oidc: if importa("oidc") { grafo.oidc.clone() } else { Vec::new() },
    })
}

/// Confere o programa inteiro com os módulos de `testes/`, sem compilar.
pub fn confere_com_testes(opts: &Options) -> Result<(), CompileError> {
    checar_grafo(&resolver_grafo_de(opts, true)?).map(drop)
}

/// O diretório de build do Cargo compartilhado entre programas (T132):
/// `TITAN_TARGET_DIR`, se definido. Sem ele, cada programa compila no seu
/// `build/<nome>/target`, como sempre — e cada um recompila o axum.
fn diretorio_de_build_compartilhado() -> Option<PathBuf> {
    std::env::var_os("TITAN_TARGET_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// O cargo decide pelo horário se um fonte mudou, e o `main.rs` acaba de ser
/// escrito. Mas se o relógio voltou (o do WSL e o de uma máquina virtual
/// acertam a hora sozinhos), o build de antes fica "mais novo" que ele, e o
/// cargo entrega o binário antigo como pronto. No diretório de build
/// compartilhado, esse binário pode ser o de **outro** programa com o mesmo
/// nome. Aqui o fonte fica sempre depois do último build.
fn depois_do_ultimo_build(fonte: &Path, release: &Path, nome: &str) -> std::io::Result<()> {
    let Some(ultimo) = hora_do_ultimo_build(release, nome) else {
        return Ok(());
    };
    if std::fs::metadata(fonte)?.modified()? > ultimo {
        return Ok(());
    }
    let arquivo = std::fs::File::options().write(true).open(fonte)?;
    arquivo.set_modified(ultimo + std::time::Duration::from_secs(1))
}

/// A maior das horas do último build de `nome`: a do binário e a de quando o
/// cargo começou (o `invoked.timestamp`), que é com a qual ele compara os
/// fontes. Se o relógio voltou no meio do build, a do começo é a maior.
fn hora_do_ultimo_build(release: &Path, nome: &str) -> Option<std::time::SystemTime> {
    let prefixo = format!("{nome}-");
    let comecos = std::fs::read_dir(release.join(".fingerprint"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&prefixo))
        .map(|e| e.path().join("invoked.timestamp"));
    comecos
        .chain([release.join(nome)])
        .filter_map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
        .max()
}

pub fn compile(opts: &Options) -> Result<PathBuf, CompileError> {
    let grafo = resolver_grafo(opts)?;
    let checados = checar_grafo(&grafo)?;
    compila_checado(opts, &grafo, &checados, &[])
}

/// O executável dos testes (T188), em `build/<nome>-testes/`: o programa, os
/// módulos de `testes/` e um `main` que os roda. `None` se o projeto não tem
/// teste nenhum.
pub fn compile_testes(opts: &Options) -> Result<Option<PathBuf>, CompileError> {
    let mut grafo = resolver_grafo_de(opts, true)?;
    let checados = checar_grafo(&grafo)?;
    let (testes, erros) = testes_do_programa(&grafo, &checados);
    if !erros.is_empty() {
        return Err(prefixados(erros, &grafo));
    }
    if testes.is_empty() {
        return Ok(None);
    }
    // Outro pacote: o do programa e o dos testes compilam cada um no seu
    // lugar, sem desfazer o build do outro.
    grafo.nome.push_str("-testes");
    com_o_sqlite(&mut grafo.bancos);
    compila_checado(opts, &grafo, &checados, &testes).map(Some)
}

/// T189: cada teste tem o seu SQLite, qualquer que seja o banco da produção.
/// A lista vazia já é ele.
fn com_o_sqlite(bancos: &mut Vec<String>) {
    if !bancos.is_empty() && !bancos.iter().any(|b| b == "sqlite") {
        bancos.push("sqlite".to_string());
    }
}

/// T195: o programa compila com as versões do `Cargo.lock` do framework, que
/// são as testadas e as que o `scripts/auditoria.sh` confere. Sem isto, cada
/// máquina pegaria a mais nova do dia. O cargo tira do arquivo o que o
/// programa não usa; por isso ele volta inteiro quando as dependências (ou o
/// do framework) mudam.
fn fixa_as_versoes(project_dir: &Path, cargo_toml: &str, do_framework: &Path) -> std::io::Result<()> {
    let texto = match std::fs::read_to_string(do_framework) {
        Ok(texto) => texto,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let texto = if cargo_toml.contains("[patch.crates-io]") { texto } else { sem_o_fork(&texto) };
    let de_que = crate::dist::hash_curto(format!("{cargo_toml}\n{texto}").as_bytes());
    let (gerado, marca) = (project_dir.join("Cargo.lock"), project_dir.join(".versoes"));
    if gerado.exists() && std::fs::read_to_string(&marca).is_ok_and(|m| m == de_que) {
        return Ok(());
    }
    std::fs::write(gerado, texto)?;
    std::fs::write(marca, de_que)
}

fn compila_checado(
    opts: &Options,
    grafo: &Grafo,
    checados: &[checker::CheckedProgram],
    testes: &[codegen::TesteDoPrograma],
) -> Result<PathBuf, CompileError> {

    let plataforma = if opts.node {
        crate::js::Plataforma::Node
    } else {
        crate::js::Plataforma::Navegador
    };
    if opts.emit_js {
        let arquivos = emitir_js(grafo, checados, plataforma)?;
        let varios = arquivos.len() > 1;
        for arquivo in &arquivos {
            if varios {
                println!("// ---- {} ----", arquivo.caminho);
            }
            print!("{}", arquivo.conteudo);
        }
        return Ok(PathBuf::new());
    }
    // Um servidor (T139) não roda no navegador: o que vai para lá é o
    // cliente das telas, que sai junto com o Rust.
    let servidor = codegen::rotas_de(&checados[grafo.principal].program).is_some();
    if servidor && opts.alvo == Alvo::Js {
        return Err(CompileError::Js(crate::js::ErroJs {
            mensagem: "um programa com `rotas` é um servidor, e o servidor é Rust: compile-o no \
                       alvo Rust (o padrão). As telas (`como tela`) levam o cliente do navegador \
                       junto, em build/<nome>/cliente/."
                .to_string(),
        }));
    }
    // O JS antes do Rust: é rápido, e um erro do alvo JS não espera o cargo.
    if opts.alvo != Alvo::Rust && !opts.emit_rust && !servidor {
        let arquivos = emitir_js(grafo, checados, plataforma)?;
        let principal_js = gravar_js(opts, grafo, &arquivos)?;
        if opts.alvo == Alvo::Js {
            return Ok(principal_js);
        }
    }

    let mut rust_code = emitir(grafo, checados, testes)?;
    // O executável de testes não chama o `main` do programa nem o servidor.
    if !testes.is_empty() {
        rust_code.insert_str(0, "#![allow(dead_code)]\n\n");
    }
    // T153: o programa com modelo leva as migrações do projeto, conferidas
    // aqui (um arquivo que não confere é erro de compilação).
    let programas: Vec<&checker::TypedProgram> = checados.iter().map(|c| &c.program).collect();
    if codegen::usa_banco(&programas) {
        rust_code.push_str(&migracoes_do_binario(grafo)?);
    }
    // Todo servidor serve `/_titan/` e `/publico/`: a tabela fica vazia sem
    // tela, ilha, CSS nem `publico/`.
    let cliente = if servidor {
        let mut fontes = emitir_cliente(grafo, checados)?.map(|m| arquivos_do_cliente(&m)).unwrap_or_default();
        if let Some(css) = estilo_do_cliente(grafo) {
            fontes.push(css);
        }
        let formularios = !registros_dos_formularios(checados).is_empty();
        let dist = crate::dist::monta(&fontes, &telas_do_dist(grafo, checados), formularios)
            .map_err(|mensagem| CompileError::Js(crate::js::ErroJs { mensagem }))?;
        rust_code.push_str(&tabela_do_cliente(&dist, &ler_publico(grafo)?));
        Some((fontes, dist))
    } else {
        None
    };

    if opts.emit_rust {
        println!("{rust_code}");
        return Ok(PathBuf::new());
    }

    let name = grafo.nome.clone();
    let project_dir = opts.out_dir.join("build").join(&name);
    let src_dir = project_dir.join("src");
    std::fs::create_dir_all(&src_dir).map_err(io_err(format!(
        "não foi possível criar o diretório '{}'",
        src_dir.display()
    )))?;

    if let Some((fontes, dist)) = &cliente {
        gravar_cliente(opts, grafo, fontes, dist)?;
    }
    // T182: o que o compilador escreveu (o admin), para quem quiser ler.
    for modulo in grafo.modulos.iter().filter(|m| !m.gerado.is_empty()) {
        let pasta = project_dir.join(&modulo.nome);
        std::fs::create_dir_all(&pasta)
            .map_err(io_err(format!("não foi possível criar o diretório '{}'", pasta.display())))?;
        for (nome, conteudo) in &modulo.gerado {
            std::fs::write(pasta.join(nome), conteudo)
                .map_err(io_err(format!("não foi possível escrever '{nome}' do módulo '{}'", modulo.nome)))?;
        }
    }
    std::fs::write(src_dir.join("main.rs"), &rust_code).map_err(io_err(
        "não foi possível escrever o main.rs gerado".to_string(),
    ))?;

    let mut deps = collect_deps(grafo);
    // T130: um programa com `rotas` é um servidor — o runtime web e o JSON
    // dos corpos, mesmo sem `import web` nem `import json`.
    if codegen::rotas_de(&checados[grafo.principal].program).is_some() {
        for (name, path) in [("titan-web", "crates/titan-web"), ("titan-json", "crates/titan-json")] {
            if !deps.iter().any(|d| d.name == name) {
                deps.push(CrateDep {
                    name,
                    path: workspace_crate_path(path),
                    features: Vec::new(),
                    sem_padrao: false,
                });
            }
        }
    }
    if !testes.is_empty() {
        for (name, path) in [("titan-teste", "crates/titan-teste"), ("titan-json", "crates/titan-json")] {
            if !deps.iter().any(|d| d.name == name) {
                deps.push(CrateDep { name, path: workspace_crate_path(path), features: Vec::new(), sem_padrao: false });
            }
        }
    }
    // T150: um programa com `modelo` usa o banco, com os drivers de
    // `[web] bancos` (o SQLite, se o manifesto não diz).
    if codegen::usa_banco(&programas) {
        deps.push(dependencia_do_banco("titan-db", "crates/titan-db", &grafo.bancos));
    }
    // T178: e o que põe tarefas na fila, os trabalhadores.
    if !codegen::tarefas_de(&checados[grafo.principal].program).is_empty() {
        deps.push(dependencia_do_banco("titan-tarefas", "crates/titan-tarefas", &grafo.bancos));
    }
    // T116: `main` assíncrona roda no executor do runtime, que só existe com
    // a feature — programa sem esse efeito não compila o tokio.
    if codegen::efeitos_do_main(&checados[grafo.principal].program).assincrono {
        for dep in deps.iter_mut().filter(|d| d.name == "titan-runtime") {
            dep.features.push("assincrono");
        }
    }
    // T118: `formato "regex"` precisa do crate `regex` no runtime.
    if checados.iter().any(|c| codegen::usa_regex(&c.program)) {
        for dep in deps.iter_mut().filter(|d| d.name == "titan-runtime") {
            dep.features.push("regex");
        }
    }
    if opts.gpu {
        for dep in deps.iter_mut().filter(|d| d.name == "titan-data") {
            dep.features.push("gpu");
        }
    }
    let mut cargo_toml = generate_cargo_toml(&name, &deps);
    if opts.rapido {
        cargo_toml.push_str(&format!("\n[profile.release.package.{name:?}]\nopt-level = 0\nincremental = true\n"));
    }
    fixa_as_versoes(&project_dir, &cargo_toml, &workspace_crate_path("Cargo.lock"))
        .map_err(io_err("não foi possível escrever o Cargo.lock gerado".to_string()))?;
    std::fs::write(project_dir.join("Cargo.toml"), cargo_toml).map_err(io_err(
        "não foi possível escrever o Cargo.toml gerado".to_string(),
    ))?;

    std::fs::write(project_dir.join("rust-toolchain.toml"), RUST_TOOLCHAIN_TOML).map_err(
        io_err("não foi possível escrever o rust-toolchain.toml gerado".to_string()),
    )?;

    let mut command = Command::new("cargo");
    command
        .arg("build")
        .arg("--release")
        .current_dir(&project_dir);
    // Sempre dito: com um `CARGO_TARGET_DIR` no ambiente de quem chama, o
    // cargo gravaria num lugar e o executável seria procurado em outro.
    // Absoluto: o cargo roda dentro do projeto, e a cópia, fora dele.
    let alvo = diretorio_de_build_compartilhado().unwrap_or_else(|| project_dir.join("target"));
    let alvo = std::path::absolute(&alvo)
        .map_err(io_err(format!("não foi possível resolver o diretório de build '{}'", alvo.display())))?;
    command.env("CARGO_TARGET_DIR", &alvo);

    if opts.verbose {
        eprintln!(
            "titanc: executando '{} build --release' em '{}'",
            command.get_program().to_string_lossy(),
            project_dir.display()
        );
    }

    let release = alvo.join("release");
    let built_binary = release.join(&name);
    depois_do_ultimo_build(&src_dir.join("main.rs"), &release, &name).map_err(io_err(
        "não foi possível acertar o horário do main.rs gerado".to_string(),
    ))?;

    let status = command.status().map_err(io_err(
        "não foi possível invocar 'cargo build --release'".to_string(),
    ))?;
    if !status.success() {
        return Err(CompileError::CargoFailed { status });
    }

    // O dos testes não é um produto do projeto: fica no lugar do build.
    let destino = if testes.is_empty() { &opts.out_dir } else { &project_dir };
    let final_binary = destino.join(&name);
    // Copia para um arquivo ao lado e renomeia por cima (T132): o binário
    // antigo pode estar rodando (`titan servir`), e escrever nele daria
    // "Text file busy"; o `rename` troca a entrada do diretório e deixa o
    // processo antigo com o arquivo dele.
    let temporario = destino.join(format!(".{name}.novo"));
    std::fs::copy(&built_binary, &temporario)
        .and_then(|_| std::fs::rename(&temporario, &final_binary))
        .map_err(io_err(format!(
            "não foi possível copiar '{}' para '{}'",
            built_binary.display(),
            final_binary.display()
        )))?;

    Ok(final_binary)
}

/// A soma do `hashbrown` do crates.io, na versão em que está o fork do Polars.
const HASHBROWN: (&str, &str) = ("0.17.1", "ed5909b6e89a2db4456e54cd5f673791d7eca6732202bbf2a9cc504fe2f9b84a");

/// O `Cargo.lock` do framework traz o `hashbrown` do fork do Polars, pelo
/// `[patch]` do workspace. O programa sem `import data` não tem esse patch, e o
/// cargo descartaria a entrada e pegaria a versão mais nova do dia. Aqui ela
/// passa a ser a mesma versão, do crates.io.
fn sem_o_fork(lock: &str) -> String {
    let (versao, soma) = HASHBROWN;
    let inicio = format!("name = \"hashbrown\"\nversion = \"{versao}\"\nsource = \"");
    let Some((antes, resto)) = lock.split_once(&format!("{inicio}git+")) else {
        return lock.to_string();
    };
    let depois = resto.split_once('\n').map_or("", |(_, depois)| depois);
    format!("{antes}{inicio}registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"{soma}\"\n{depois}")
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::lexer;
    use crate::parser;

    fn examples_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
    }

    fn temp_out_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "titanc-driver-test-{label}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("cria diretório temporário de teste");
        dir
    }

    /// O relógio que volta não faz o cargo entregar o binário de antes: nem
    /// quando ele volta entre dois builds, nem no meio de um.
    #[test]
    fn t198_o_fonte_fica_depois_do_ultimo_build() {
        let dir = temp_out_dir("relogio");
        let (release, fonte) = (dir.join("release"), dir.join("main.rs"));
        let digital = release.join(".fingerprint/site-0123456789abcdef");
        std::fs::create_dir_all(&digital).expect("pasta");
        let agora = std::time::SystemTime::now();
        let grava = |caminho: &Path, segundos: i64| {
            std::fs::write(caminho, "x").expect("grava");
            let quando = if segundos < 0 {
                agora - std::time::Duration::from_secs(segundos.unsigned_abs())
            } else {
                agora + std::time::Duration::from_secs(segundos.unsigned_abs())
            };
            std::fs::File::options().write(true).open(caminho).and_then(|f| f.set_modified(quando)).expect("hora");
            quando
        };
        let hora = || std::fs::metadata(&fonte).and_then(|m| m.modified()).expect("hora");

        // Sem build nenhum antes, e com um mais velho, o fonte fica como está.
        let escrito = grava(&fonte, 0);
        depois_do_ultimo_build(&fonte, &release, "site").expect("acerta");
        assert_eq!(hora(), escrito);
        grava(&release.join("site"), -5);
        grava(&digital.join("invoked.timestamp"), -8);
        depois_do_ultimo_build(&fonte, &release, "site").expect("acerta");
        assert_eq!(hora(), escrito);

        // O build começou "depois" (o relógio voltou no meio dele).
        let comeco = grava(&digital.join("invoked.timestamp"), 2);
        depois_do_ultimo_build(&fonte, &release, "outro").expect("acerta");
        assert_eq!(hora(), escrito, "o build de outro programa não conta");
        depois_do_ultimo_build(&fonte, &release, "site").expect("acerta");
        assert!(hora() > comeco);

        // E o binário mais novo que o fonte, como antes.
        grava(&fonte, 0);
        let binario = grava(&release.join("site"), 30);
        depois_do_ultimo_build(&fonte, &release, "site").expect("acerta");
        assert!(hora() > binario);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t195_as_versoes_sao_as_do_framework() {
        let dir = std::env::temp_dir().join(format!("titan-t195-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("pasta");
        let nosso = dir.join("nosso.lock");
        let le = || std::fs::read_to_string(dir.join("Cargo.lock")).ok();
        // O compilador fora do repositório: segue sem o arquivo.
        fixa_as_versoes(&dir, "a", &nosso).expect("sem ele");
        assert_eq!(le(), None);

        std::fs::write(&nosso, "tudo").expect("grava");
        fixa_as_versoes(&dir, "a", &nosso).expect("o primeiro build");
        assert_eq!(le().as_deref(), Some("tudo"));
        // O cargo o enxugou: um build igual não o refaz.
        std::fs::write(dir.join("Cargo.lock"), "só o que usa").expect("o cargo");
        fixa_as_versoes(&dir, "a", &nosso).expect("de novo");
        assert_eq!(le().as_deref(), Some("só o que usa"));
        // Uma dependência nova, ou outra versão no do framework: volta inteiro.
        fixa_as_versoes(&dir, "b", &nosso).expect("outra dependência");
        assert_eq!(le().as_deref(), Some("tudo"));
        std::fs::write(&nosso, "corrigido").expect("grava");
        fixa_as_versoes(&dir, "b", &nosso).expect("outra versão");
        assert_eq!(le().as_deref(), Some("corrigido"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Só o programa com `import data` leva o fork do `hashbrown`. Os outros,
    /// a mesma versão do crates.io. Se este teste falhar depois de atualizar o
    /// fork, a versão e a soma do `HASHBROWN` precisam acompanhar.
    #[test]
    fn t195_o_fork_do_polars_fica_com_o_polars() {
        let nosso = std::fs::read_to_string(workspace_crate_path("Cargo.lock")).expect("o Cargo.lock do framework");
        assert_eq!(nosso.matches("source = \"git+").count(), 1, "outro pacote de fora do crates.io");
        let web = sem_o_fork(&nosso);
        assert!(!web.contains("source = \"git+"), "o hashbrown do fork mudou de versão");
        assert_eq!(web.matches("name = \"hashbrown\"").count(), nosso.matches("name = \"hashbrown\"").count());

        let dir = temp_out_dir("fork");
        let framework = workspace_crate_path("Cargo.lock");
        fixa_as_versoes(&dir, "[dependencies]", &framework).expect("sem o patch");
        assert_eq!(std::fs::read_to_string(dir.join("Cargo.lock")).expect("lê"), web);
        fixa_as_versoes(&dir, "[patch.crates-io]", &framework).expect("com o patch");
        assert_eq!(std::fs::read_to_string(dir.join("Cargo.lock")).expect("lê"), nosso);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn emit_rust_nao_grava_arquivos_nem_invoca_cargo() {
        let out_dir = temp_out_dir("emit-rust");
        let opts = Options {
            input: examples_dir().join("hello.titan"),
            manifesto: None,
            out_dir: out_dir.clone(),
            emit_rust: true,
            verbose: false,
            gpu: false,
            alvo: Alvo::Rust,
            node: false,
            emit_js: false,
            rapido: false,
        };

        compile(&opts).unwrap_or_else(|e| panic!("esperava sucesso: {e}"));

        assert!(!out_dir.join("build").exists());
        let _ = std::fs::remove_dir_all(&out_dir);
    }

    #[test]
    fn gera_cargo_toml_com_workspace_vazio_e_path_absoluto() {
        let runtime_path = runtime_crate_path();
        let deps = vec![CrateDep {
            name: "titan-runtime",
            path: runtime_path.clone(),
            features: Vec::new(),
            sem_padrao: false,
        }];
        let toml = generate_cargo_toml("hello", &deps);
        assert!(toml.starts_with("[workspace]\n"));
        assert!(runtime_path.is_absolute());
        assert!(toml.contains(&format!("path = {runtime_path:?}")));
    }

    #[test]
    fn dependencia_com_feature_sai_com_a_lista_de_features() {
        let deps = vec![CrateDep {
            name: "titan-data",
            path: PathBuf::from("/x/titan-data"),
            features: vec!["gpu"],
            sem_padrao: false,
        }];
        let toml = generate_cargo_toml("dados", &deps);
        assert!(
            toml.contains("titan-data = { path = \"/x/titan-data\", features = [\"gpu\"] }"),
            "{toml}"
        );
    }

    #[test]
    fn t150_titan_db_sai_sem_as_features_padrao_e_com_os_bancos_pedidos() {
        let dep = dependencia_do_banco("titan-db", "crates/titan-db", &[]);
        assert_eq!(dep.features, ["sqlite"]);
        let toml = generate_cargo_toml("app", &[dep]);
        assert!(toml.contains("titan-db = { path = "), "{toml}");
        assert!(toml.contains(", default-features = false, features = [\"sqlite\"] }"), "{toml}");
        // A ordem é a de `BANCOS`, e não a do manifesto.
        // T189: os testes de um projeto só com Postgres levam o SQLite.
        let mut bancos = vec!["postgres".to_string()];
        com_o_sqlite(&mut bancos);
        assert_eq!(dependencia_do_banco("titan-db", "crates/titan-db", &bancos).features, ["sqlite", "postgres"]);
        let mut bancos = Vec::new();
        com_o_sqlite(&mut bancos);
        assert!(bancos.is_empty());
        let dep = dependencia_do_banco("titan-db", "crates/titan-db", &["mysql".to_string(), "postgres".to_string()]);
        assert_eq!(dep.features, ["postgres", "mysql"]);
    }

    /// Grafo de um arquivo só a partir de um fonte em memória, para os
    /// testes de dependência que não precisam de um projeto em disco.
    /// Desde a T83 `collect_deps` recebe o grafo, e não o `Program` — é o
    /// grafo que sabe de todos os módulos.
    fn grafo_de_fonte(nome: &str, fonte: &str) -> Grafo {
        let tokens = lexer::lex(fonte).unwrap();
        let programa = parser::parse(&tokens).unwrap();
        Grafo {
            nome: nome.to_string(),
            modulos: vec![grafo::Modulo {
                gerado: Vec::new(),
                templates: Vec::new(),
                usos: Vec::new(),
                estilos: Vec::new(),
                nome: nome.to_string(),
                caminho: PathBuf::from(format!("{nome}.titan")),
                fonte: fonte.to_string(),
                programa,
                dependencias: Vec::new(),
            }],
            principal: 0,
            raiz: None,
            bancos: Vec::new(),
            sementes: None,
            limite_de_envio: None,
            traducoes: Default::default(),
            oidc: Vec::new(),
            testes: Vec::new(),
        }
    }

    #[test]
    fn programa_sem_import_so_depende_do_titan_runtime() {
        let source = "function main(args: {string}): integer\n    print(\"oi\")\n    return 0\nend";

        let deps = collect_deps(&grafo_de_fonte("sem_import", source));

        assert_eq!(deps.len(), 1);
        assert_eq!(deps[0].name, "titan-runtime");
    }

    #[test]
    fn programa_com_import_ganha_dependencia_do_modulo() {
        let source = "import data\n\nfunction main(args: {string}): integer\n    return 0\nend";

        let deps = collect_deps(&grafo_de_fonte("com_data", source));

        assert_eq!(deps.len(), 2);
        assert_eq!(deps[0].name, "titan-runtime");
        assert_eq!(deps[1].name, "titan-data");

        let toml = generate_cargo_toml("com_data", &deps);
        assert!(toml.contains("titan-runtime = "));
        assert!(toml.contains("titan-data = "));
        assert!(toml.contains("[patch.crates-io]\nhashbrown = "));
    }

    #[test]
    fn programa_sem_data_nao_recebe_patch_do_polars() {
        let source = "function main(args: {string}): integer\n    return 0\nend";

        let deps = collect_deps(&grafo_de_fonte("sem_data", source));

        assert!(!generate_cargo_toml("sem_data", &deps).contains("[patch"));
    }

    #[test]
    fn compila_e_produz_executavel_que_imprime_e_retorna_zero() {
        let out_dir = temp_out_dir("full-build");
        let opts = Options {
            input: examples_dir().join("hello.titan"),
            manifesto: None,
            out_dir: out_dir.clone(),
            emit_rust: false,
            verbose: false,
            gpu: false,
            alvo: Alvo::Rust,
            node: false,
            emit_js: false,
            rapido: false,
        };

        let binary = compile(&opts).unwrap_or_else(|e| panic!("esperava sucesso: {e}"));
        assert_eq!(binary, out_dir.join("hello"));
        assert!(binary.exists());

        let output = Command::new(&binary)
            .output()
            .expect("executa o binário gerado");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "Olá, mundo!\n");
        assert_eq!(output.status.code(), Some(0));

        let _ = std::fs::remove_dir_all(&out_dir);
    }

    #[test]
    fn erro_lexico_nao_gera_arquivos() {
        let out_dir = temp_out_dir("lex-error");
        let bad_source = out_dir.join("ruim.titan");
        std::fs::write(&bad_source, "\"sem fechar").unwrap();

        let opts = Options {
            input: bad_source,

            manifesto: None,
            out_dir: out_dir.clone(),
            emit_rust: false,
            verbose: false,
            gpu: false,
            alvo: Alvo::Rust,
            node: false,
            emit_js: false,
            rapido: false,
        };

        let err = compile(&opts).unwrap_err();
        assert!(matches!(err, CompileError::Lex(_)));
        assert!(!out_dir.join("build").exists());

        let _ = std::fs::remove_dir_all(&out_dir);
    }

    #[test]
    fn erro_de_tipo_nao_gera_arquivos() {
        let out_dir = temp_out_dir("check-error");
        let bad_source = out_dir.join("ruim.titan");
        std::fs::write(
            &bad_source,
            "function main(args: {string}): integer\n    print(42)\n    return 0\nend",
        )
        .unwrap();

        let opts = Options {
            input: bad_source,

            manifesto: None,
            out_dir: out_dir.clone(),
            emit_rust: false,
            verbose: false,
            gpu: false,
            alvo: Alvo::Rust,
            node: false,
            emit_js: false,
            rapido: false,
        };

        let err = compile(&opts).unwrap_err();
        assert!(matches!(err, CompileError::Check(_)));
        assert!(!out_dir.join("build").exists());

        let _ = std::fs::remove_dir_all(&out_dir);
    }

    // ------------------------------------------------------------------
    // T80 — manifesto e grafo de módulos
    // ------------------------------------------------------------------

    /// Monta um programa multi-módulo em disco e devolve o diretório raiz.
    fn projeto(rotulo: &str, arquivos: &[(&str, &str)]) -> PathBuf {
        let dir = temp_out_dir(rotulo);
        std::fs::create_dir_all(dir.join("src")).expect("cria src/");
        for (nome, conteudo) in arquivos {
            std::fs::write(dir.join(nome), conteudo).expect("escreve arquivo do projeto");
        }
        dir
    }

    fn opts_de(dir: &Path, manifesto: Option<PathBuf>, input: PathBuf) -> Options {
        Options {
            input,
            manifesto,
            out_dir: dir.to_path_buf(),
            emit_rust: true,
            verbose: false,
            gpu: false,
            alvo: Alvo::Rust,
            node: false,
            emit_js: false,
            rapido: false,
        }
    }

    /// Executa um binário recém-copiado, tolerando o `ExecutableFileBusy`
    /// que o Linux devolve enquanto o descritor de escrita do `fs::copy`
    /// ainda não fechou de fato — um `execve` num arquivo aberto para
    /// escrita é `ETXTBSY`, e sob paralelismo de testes a janela existe.
    /// Não é defeito do compilador, e sim do instante em que se executa.
    fn executar(binario: &Path) -> std::process::Output {
        for _ in 0..50 {
            match Command::new(binario).output() {
                Ok(saida) => return saida,
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(e) => panic!("executa o binário: {e}"),
            }
        }
        panic!("o binário seguiu ocupado depois de 1s");
    }

    const MAIN_VAZIA: &str =
        "function main(args: {string}): integer\n    print(\"ok\")\n    return 0\nend\n";

    /// O critério de aceite central da T80: sem manifesto, o Rust emitido
    /// para cada exemplo tem de ser **exatamente** o de antes. Aqui isso é
    /// verificado pela via mais direta possível — o grafo de um vértice
    /// produz o mesmo `TypedProgram` que o `read_to_string` + parse fazia,
    /// e portanto o mesmo Rust.
    #[test]
    fn arquivo_unico_emite_o_mesmo_rust_que_o_pipeline_direto() {
        for exemplo in ["hello", "nucleo", "compostos", "dados", "lexer"] {
            let caminho = examples_dir().join(format!("{exemplo}.titan"));

            // O pipeline de antes da T80, escrito à mão.
            let fonte = std::fs::read_to_string(&caminho).expect("lê o exemplo");
            let tokens = lexer::lex(&fonte).expect("exemplo lexa");
            let programa = parser::parse(&tokens).expect("exemplo parseia");
            let direto =
                codegen::generate(&checker::check(&programa).expect("exemplo tipa").program)
                    .expect("exemplo emite");

            // O pipeline da T80, pelo grafo.
            let grafo = grafo::resolver(&caminho, None).expect("arquivo único resolve");
            assert!(grafo.arquivo_unico(), "{exemplo} deveria ser arquivo único");
            let pelo_grafo = codegen::generate(
                &checar_grafo(&grafo).expect("exemplo tipa pelo grafo")[grafo.principal].program,
            )
            .expect("exemplo emite pelo grafo");

            assert_eq!(
                direto, pelo_grafo,
                "o Rust de '{exemplo}.titan' mudou com a T80"
            );
        }
    }

    #[test]
    fn arquivo_unico_nomeia_o_programa_pelo_stem_como_antes() {
        let grafo = grafo::resolver(&examples_dir().join("hello.titan"), None)
            .expect("arquivo único resolve");

        assert_eq!(grafo.nome, "hello");
    }

    #[test]
    fn titan_toml_ao_lado_do_fonte_e_usado_sem_a_opcao() {
        let dir = projeto(
            "acha-manifesto",
            &[
                ("src/main.titan", MAIN_VAZIA),
                (
                    "src/titan.toml",
                    "[pacote]\nnome = \"achado\"\nprincipal = \"main.titan\"\n",
                ),
            ],
        );

        let opts = opts_de(&dir, None, dir.join("src/main.titan"));
        let grafo = resolver_grafo(&opts).expect("o manifesto ao lado é achado");

        assert_eq!(grafo.nome, "achado");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manifesto_explicito_dispensa_o_arquivo_de_entrada() {
        let dir = projeto(
            "manifesto-explicito",
            &[
                ("src/main.titan", MAIN_VAZIA),
                (
                    "titan.toml",
                    "[pacote]\nnome = \"explicito\"\nprincipal = \"src/main.titan\"\n",
                ),
            ],
        );

        // `input` vazio é o que a CLI passa quando só `--manifesto` foi dado.
        let opts = opts_de(&dir, Some(dir.clone()), PathBuf::new());
        let grafo = resolver_grafo(&opts).expect("o manifesto explícito basta");

        assert_eq!(grafo.nome, "explicito");
        assert_eq!(grafo.principal().caminho, dir.join("src/main.titan"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ciclo_de_imports_falha_antes_de_qualquer_checagem() {
        let dir = projeto(
            "ciclo",
            &[
                ("src/main.titan", "import a\n"),
                ("src/a.titan", "import b\n"),
                ("src/b.titan", "import a\n"),
                (
                    "titan.toml",
                    "[pacote]\nnome = \"p\"\nprincipal = \"src/main.titan\"\n\n                     [modulos]\na = \"src/a.titan\"\nb = \"src/b.titan\"\n",
                ),
            ],
        );

        let opts = opts_de(&dir, Some(dir.clone()), PathBuf::new());
        let erro = compile(&opts).expect_err("o ciclo a → b → a deve ser rejeitado");

        // O erro é de grafo, e não de checagem: nenhum dos módulos chegou a
        // ser tipado, embora nenhum deles tenha `main`.
        assert!(
            matches!(erro, CompileError::Grafo(grafo::GrafoError::Ciclo { .. })),
            "esperava erro de ciclo, veio: {erro}"
        );
        assert!(
            erro.to_string().contains("ciclo: a → b → a"),
            "a mensagem precisa nomear o ciclo: {erro}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn modulo_declarado_mas_inexistente_da_erro_claro() {
        let dir = projeto(
            "modulo-sumido",
            &[
                ("src/main.titan", MAIN_VAZIA),
                (
                    "titan.toml",
                    "[pacote]\nnome = \"p\"\nprincipal = \"src/main.titan\"\n\n                     [modulos]\nlexer = \"src/lexer.titan\"\n",
                ),
            ],
        );

        let opts = opts_de(&dir, Some(dir.clone()), PathBuf::new());
        let erro = compile(&opts).expect_err("'src/lexer.titan' não existe");

        let mensagem = erro.to_string();
        assert!(
            mensagem.contains("o módulo 'lexer' aponta para"),
            "mensagem inesperada: {mensagem}"
        );
        assert!(
            mensagem.contains("que não existe"),
            "mensagem inesperada: {mensagem}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn erros_de_checagem_de_varios_modulos_saem_juntos_e_prefixados() {
        // Dois módulos, cada um com um erro de tipo diferente. Os dois têm de
        // aparecer numa compilação só, cada um nomeando o seu módulo.
        let dir = projeto(
            "erros-juntos",
            &[
                (
                    "src/main.titan",
                    "function main(args: {string}): integer\n    print(42)\n    return 0\nend\n",
                ),
                (
                    "src/util.titan",
                    "function util(): integer\n    return \"texto\"\nend\n",
                ),
                (
                    "titan.toml",
                    "[pacote]\nnome = \"p\"\nprincipal = \"src/main.titan\"\n\n                     [modulos]\nutil = \"src/util.titan\"\n",
                ),
            ],
        );

        let opts = opts_de(&dir, Some(dir.clone()), PathBuf::new());
        let erro = compile(&opts).expect_err("os dois módulos têm erro de tipo");

        let mensagem = erro.to_string();
        assert!(
            mensagem.contains("em 'util':"),
            "faltou o erro de 'util': {mensagem}"
        );
        assert!(
            mensagem.contains("em 'p':"),
            "faltou o erro do principal: {mensagem}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn erro_de_arquivo_unico_nao_ganha_prefixo_de_modulo() {
        // O contraponto do teste acima: num programa de um arquivo só, dizer
        // "em 'ruim'" seria ruído, e mudaria a mensagem que sempre saiu.
        let out_dir = temp_out_dir("sem-prefixo");
        let fonte = out_dir.join("ruim.titan");
        std::fs::write(
            &fonte,
            "function main(args: {string}): integer\n    print(42)\n    return 0\nend",
        )
        .unwrap();

        let erro = compile(&opts_de(&out_dir, None, fonte)).expect_err("erro de tipo");

        assert!(
            !erro.to_string().contains("em 'ruim'"),
            "arquivo único não deve ganhar prefixo: {erro}"
        );

        let _ = std::fs::remove_dir_all(&out_dir);
    }

    #[test]
    fn manifesto_da_o_nome_do_executavel_e_do_diretorio_de_build() {
        let dir = projeto(
            "nome-do-build",
            &[
                ("src/main.titan", MAIN_VAZIA),
                (
                    "titan.toml",
                    "[pacote]\nnome = \"batizado\"\nprincipal = \"src/main.titan\"\n",
                ),
            ],
        );

        let opts = Options {
            input: PathBuf::new(),
            manifesto: Some(dir.clone()),
            out_dir: dir.clone(),
            emit_rust: false,
            verbose: false,
            gpu: false,
            alvo: Alvo::Rust,
            node: false,
            emit_js: false,
            rapido: false,
        };

        let binario = compile(&opts).unwrap_or_else(|e| panic!("esperava sucesso: {e}"));

        // O nome vem de `pacote.nome`, e não do stem `main` do arquivo.
        assert_eq!(binario, dir.join("batizado"));
        assert!(dir.join("build").join("batizado").is_dir());

        let saida = executar(&binario);
        assert_eq!(String::from_utf8_lossy(&saida.stdout), "ok\n");
        assert_eq!(saida.status.code(), Some(0));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Um `titan.toml` com os módulos dados, sempre com o mesmo principal.
    fn manifesto_de(modulos: &[(&str, &str)]) -> String {
        let mut out =
            String::from("[pacote]\nnome = \"p\"\nprincipal = \"src/main.titan\"\n\n[modulos]\n");
        for (nome, caminho) in modulos {
            out.push_str(&format!("{nome} = \"{caminho}\"\n"));
        }
        out
    }

    #[test]
    fn t81_programa_de_tres_modulos_checa() {
        // O critério de aceite da T81 pelo driver: `main` importa `parser`,
        // `parser` importa `lexer`, e o `record` declarado em `lexer`
        // atravessa os dois saltos. A emissão de Rust é a T82 — até lá, o
        // que se prova aqui é que o programa **tipa**, e o corte de
        // `compile` diz por que ainda não gera binário.
        let dir = projeto(
            "t81-tres",
            &[
                (
                    "src/lexer.titan",
                    "record Token\n    linha: integer\nend\n\
                     function novo(linha: integer): Token\n\
                     \x20   local t: Token = {linha = linha}\n    return t\nend\n",
                ),
                (
                    "src/parser.titan",
                    "import lexer\n\
                     function primeiro(): lexer.Token\n    return lexer.novo(7)\nend\n",
                ),
                (
                    "src/main.titan",
                    "import parser\n\
                     function main(args: {string}): integer\n\
                     \x20   local n: integer = parser.primeiro().linha\n\
                     \x20   return n\nend\n",
                ),
                (
                    "titan.toml",
                    &manifesto_de(&[("lexer", "src/lexer.titan"), ("parser", "src/parser.titan")]),
                ),
            ],
        );

        let opts = opts_de(&dir, Some(dir.clone()), PathBuf::new());
        let grafo = resolver_grafo(&opts).expect("o grafo resolve");
        checar_grafo(&grafo).unwrap_or_else(|e| panic!("os três módulos deveriam tipar: {e}"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t81_erro_de_tipo_entre_modulos_nomeia_o_modulo_de_origem() {
        // A assinatura atravessa a fronteira de verdade, e o erro aponta o
        // arquivo onde a chamada errada está — não o que declarou a função.
        let dir = projeto(
            "t81-erro-entre-modulos",
            &[
                (
                    "src/lexer.titan",
                    "function novo(linha: integer): integer\n    return linha\nend\n",
                ),
                (
                    "src/main.titan",
                    "import lexer\n\
                     function main(args: {string}): integer\n\
                     \x20   print(lexer.novo(\"sete\"))\n    return 0\nend\n",
                ),
                ("titan.toml", &manifesto_de(&[("lexer", "src/lexer.titan")])),
            ],
        );

        let opts = opts_de(&dir, Some(dir.clone()), PathBuf::new());
        let erro = compile(&opts).expect_err("string não é integer");

        let mensagem = erro.to_string();
        assert!(
            mensagem.contains("em 'p':"),
            "o erro é de quem chamou, e é 'p' quem chamou: {mensagem}"
        );
        assert!(
            mensagem.contains("lexer.novo"),
            "a mensagem precisa nomear a função: {mensagem}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t81_local_function_de_outro_modulo_e_recusada_pelo_driver() {
        let dir = projeto(
            "t81-local",
            &[
                (
                    "src/lexer.titan",
                    "local function interna(): integer\n    return 1\nend\n\
                     function publica(): integer\n    return interna()\nend\n",
                ),
                (
                    "src/main.titan",
                    "import lexer\n\
                     function main(args: {string}): integer\n\
                     \x20   local n: integer = lexer.interna()\n    return n\nend\n",
                ),
                ("titan.toml", &manifesto_de(&[("lexer", "src/lexer.titan")])),
            ],
        );

        let opts = opts_de(&dir, Some(dir.clone()), PathBuf::new());
        let erro = compile(&opts).expect_err("`local function` não é exportada");

        assert!(
            erro.to_string()
                .contains("é uma `local function` do módulo 'lexer'"),
            "mensagem inesperada: {erro}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t81_modulo_importado_nao_precisa_de_main() {
        // Antes da T81, `checar_grafo` exigia uma `main` de **todo** módulo —
        // o que tornava um `lexer.titan` impossível de escrever. Este teste é
        // o que fixa a regra nova: só o principal precisa dela.
        let dir = projeto(
            "t81-sem-main",
            &[
                (
                    "src/lexer.titan",
                    "function novo(): integer\n    return 0\nend\n",
                ),
                ("src/main.titan", MAIN_VAZIA),
                ("titan.toml", &manifesto_de(&[("lexer", "src/lexer.titan")])),
            ],
        );

        let opts = opts_de(&dir, Some(dir.clone()), PathBuf::new());
        let grafo = resolver_grafo(&opts).expect("o grafo resolve");

        // `lexer.titan` não tem `main`, e mesmo assim os dois módulos checam.
        checar_grafo(&grafo)
            .unwrap_or_else(|e| panic!("um módulo importado não precisa de main: {e}"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t81_principal_sem_main_continua_sendo_erro() {
        // O contraponto: a exigência não sumiu, mudou de alcance.
        let dir = projeto(
            "t81-principal-sem-main",
            &[
                (
                    "src/main.titan",
                    "function nada(): integer\n    return 0\nend\n",
                ),
                (
                    "titan.toml",
                    "[pacote]\nnome = \"p\"\nprincipal = \"src/main.titan\"\n",
                ),
            ],
        );

        let opts = opts_de(&dir, Some(dir.clone()), PathBuf::new());
        let erro = compile(&opts).expect_err("o principal precisa de main");

        assert!(
            erro.to_string()
                .contains("função 'main' precisa ter a assinatura"),
            "mensagem inesperada: {erro}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t81_import_desconhecido_em_programa_com_manifesto_lista_as_duas_fontes() {
        // Aqui o erro vem do **grafo** (T80), que resolve o `import` antes de
        // qualquer checagem; a mensagem do checker (T81) cobre o mesmo caso
        // quando o módulo chega até ele. As duas listam as duas fontes.
        let dir = projeto(
            "t81-import-sumido",
            &[
                (
                    "src/main.titan",
                    "import sumido\n\
                     function main(args: {string}): integer\n    return 0\nend\n",
                ),
                (
                    "src/lexer.titan",
                    "function novo(): integer\n    return 0\nend\n",
                ),
                ("titan.toml", &manifesto_de(&[("lexer", "src/lexer.titan")])),
            ],
        );

        let opts = opts_de(&dir, Some(dir.clone()), PathBuf::new());
        let erro = compile(&opts).expect_err("'sumido' não existe");

        let mensagem = erro.to_string();
        assert!(
            mensagem.contains("capabilities: data, texto, io"),
            "faltou listar as capabilities: {mensagem}"
        );
        assert!(
            mensagem.contains("declarados no manifesto: lexer"),
            "faltou listar os módulos do manifesto: {mensagem}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    // ------------------------------------------------------------------
    // T82 — um `mod` Rust por módulo Titan
    // ------------------------------------------------------------------

    /// O Rust que `--emit-rust` imprimiria, sem passar por stdout.
    fn rust_de(opts: &Options) -> String {
        let grafo = resolver_grafo(opts).unwrap_or_else(|e| panic!("o grafo resolve: {e}"));
        let checados = checar_grafo(&grafo).unwrap_or_else(|e| panic!("os módulos tipam: {e}"));
        emitir(&grafo, &checados, &[]).unwrap_or_else(|e| panic!("a emissão funciona: {e}"))
    }

    #[test]
    fn t82_emite_um_mod_por_modulo_com_as_referencias_qualificadas() {
        // O critério de aceite da T82 sobre o `--emit-rust`: os `mod`
        // aparecem, e o que atravessa a fronteira sai qualificado.
        let dir = projeto(
            "t82-tres-mods",
            &[
                (
                    "src/lexer.titan",
                    "record Token\n    linha: integer\nend\n\
                     function novo(linha: integer): Token\n\
                     \x20   local t: Token = {linha = linha}\n    return t\nend\n",
                ),
                (
                    "src/parser.titan",
                    "import lexer\n\
                     function primeiro(): lexer.Token\n    return lexer.novo(7)\nend\n",
                ),
                (
                    "src/main.titan",
                    "import parser\n\
                     function main(args: {string}): integer\n\
                     \x20   return parser.primeiro().linha\nend\n",
                ),
                (
                    "titan.toml",
                    &manifesto_de(&[("lexer", "src/lexer.titan"), ("parser", "src/parser.titan")]),
                ),
            ],
        );

        let rust = rust_de(&opts_de(&dir, Some(dir.clone()), PathBuf::new()));

        // Um `mod` por módulo declarado, mais o principal.
        assert!(
            rust.contains("pub mod lexer {"),
            "faltou o mod lexer:\n{rust}"
        );
        assert!(
            rust.contains("pub mod parser {"),
            "faltou o mod parser:\n{rust}"
        );
        assert!(
            rust.contains("pub mod p {"),
            "faltou o mod principal:\n{rust}"
        );

        // O `record` sai **uma vez**, dentro do módulo que o declara.
        assert_eq!(
            rust.matches("pub struct Token {").count(),
            1,
            "o record tem de sair uma vez só:\n{rust}"
        );

        // Referência de fora do módulo de origem: qualificada.
        assert!(
            rust.contains("-> crate::lexer::Token"),
            "o retorno de 'parser.primeiro' tem de ser qualificado:\n{rust}"
        );
        assert!(
            rust.contains("crate::lexer::titan_novo(7)"),
            "a chamada entre módulos tem de ser qualificada:\n{rust}"
        );
        assert!(
            rust.contains("crate::parser::titan_primeiro()"),
            "a chamada do principal tem de ser qualificada:\n{rust}"
        );

        // Dentro do próprio módulo, o nome sai **nu**: qualificar seria
        // ruído, e é o que mantém o arquivo único intacto.
        assert!(
            rust.contains("let t: Token ="),
            "dentro de 'lexer' o record é 'Token' e nada mais:\n{rust}"
        );

        // O shim chama a `main` do principal, e não um `titan_main` solto.
        assert!(
            rust.contains("std::process::exit(crate::p::titan_main(&mut args) as i32);"),
            "o shim tem de chamar a main do módulo principal:\n{rust}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t82_programa_de_tres_modulos_compila_e_roda_com_a_saida_certa() {
        // A execução real: o `record` construído em `lexer`, devolvido por
        // `parser` e lido pelo principal chega com o valor certo.
        let dir = projeto(
            "t82-roda",
            &[
                (
                    "src/lexer.titan",
                    "record Token\n    linha: integer\nend\n\
                     function novo(linha: integer): Token\n\
                     \x20   local t: Token = {linha = linha}\n    return t\nend\n",
                ),
                (
                    "src/parser.titan",
                    "import lexer\n\
                     function primeiro(): lexer.Token\n    return lexer.novo(7)\nend\n",
                ),
                (
                    "src/main.titan",
                    "import parser\n\
                     function main(args: {string}): integer\n\
                     \x20   local t: integer = parser.primeiro().linha\n\
                     \x20   print(\"linha: \" .. t)\n    return 0\nend\n",
                ),
                (
                    "titan.toml",
                    &manifesto_de(&[("lexer", "src/lexer.titan"), ("parser", "src/parser.titan")]),
                ),
            ],
        );

        let opts = Options {
            input: PathBuf::new(),
            manifesto: Some(dir.clone()),
            out_dir: dir.clone(),
            emit_rust: false,
            verbose: false,
            gpu: false,
            alvo: Alvo::Rust,
            node: false,
            emit_js: false,
            rapido: false,
        };
        let binario = compile(&opts).unwrap_or_else(|e| panic!("esperava sucesso: {e}"));

        let saida = executar(&binario);
        assert_eq!(String::from_utf8_lossy(&saida.stdout), "linha: 7\n");
        assert_eq!(saida.status.code(), Some(0));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t82_enum_de_um_modulo_usado_em_outro_sai_qualificado_e_roda() {
        // O mesmo que o record, para o tipo soma (T74–T77): a construção da
        // variante e o padrão do `match` têm de concordar no caminho
        // qualificado, senão o rustc recusa em inglês.
        let dir = projeto(
            "t82-enum",
            &[
                (
                    "src/tipos.titan",
                    "enum Cor\n    Vermelho\n    Rgb(integer)\nend\n\
                     function vermelho(): Cor\n    return Vermelho\nend\n",
                ),
                (
                    "src/main.titan",
                    "import tipos\n\
                     function main(args: {string}): integer\n\
                     \x20   local c: tipos.Cor = tipos.vermelho()\n\
                     \x20   local n: integer = match c with\n\
                     \x20       Vermelho then\n\
                     \x20           1\n\
                     \x20       Rgb(v) then\n\
                     \x20           v\n\
                     \x20   end\n\
                     \x20   print(\"cor: \" .. n)\n    return 0\nend\n",
                ),
                ("titan.toml", &manifesto_de(&[("tipos", "src/tipos.titan")])),
            ],
        );

        let rust = rust_de(&opts_de(&dir, Some(dir.clone()), PathBuf::new()));
        assert!(
            rust.contains("crate::tipos::Cor::Vermelho"),
            "a variante tem de sair qualificada de fora do módulo:\n{rust}"
        );
        assert_eq!(
            rust.matches("pub enum Cor {").count(),
            1,
            "o enum tem de sair uma vez só:\n{rust}"
        );

        let opts = Options {
            input: PathBuf::new(),
            manifesto: Some(dir.clone()),
            out_dir: dir.clone(),
            emit_rust: false,
            verbose: false,
            gpu: false,
            alvo: Alvo::Rust,
            node: false,
            emit_js: false,
            rapido: false,
        };
        let binario = compile(&opts).unwrap_or_else(|e| panic!("esperava sucesso: {e}"));
        let saida = executar(&binario);
        assert_eq!(String::from_utf8_lossy(&saida.stdout), "cor: 1\n");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t82_local_function_fica_privada_dentro_do_mod() {
        // O `pub` que a T81 decidiu passa a **significar** algo: dentro de um
        // `mod`, `local function` é privada de verdade para o rustc, e não só
        // por convenção do checker.
        let dir = projeto(
            "t82-local-privada",
            &[
                (
                    "src/lexer.titan",
                    "local function interna(): integer\n    return 1\nend\n\
                     function publica(): integer\n    return interna()\nend\n",
                ),
                (
                    "src/main.titan",
                    "import lexer\n\
                     function main(args: {string}): integer\n\
                     \x20   return lexer.publica() - 1\nend\n",
                ),
                ("titan.toml", &manifesto_de(&[("lexer", "src/lexer.titan")])),
            ],
        );

        let rust = rust_de(&opts_de(&dir, Some(dir.clone()), PathBuf::new()));
        assert!(
            rust.contains("fn titan_interna()") && !rust.contains("pub fn titan_interna()"),
            "a `local function` não pode sair `pub`:\n{rust}"
        );
        assert!(
            rust.contains("pub fn titan_publica()"),
            "a função exportada tem de sair `pub`:\n{rust}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t82_modulo_declarado_e_nunca_importado_tambem_vira_mod() {
        // O manifesto é a fonte da verdade sobre o que faz parte do
        // programa; um módulo declarado e não importado é um vértice isolado
        // do grafo (T80), e some do `main.rs` só se o usuário o tirar do
        // `titan.toml`.
        let dir = projeto(
            "t82-orfao",
            &[
                (
                    "src/orfao.titan",
                    "function nunca(): integer\n    return 0\nend\n",
                ),
                ("src/main.titan", MAIN_VAZIA),
                ("titan.toml", &manifesto_de(&[("orfao", "src/orfao.titan")])),
            ],
        );

        let rust = rust_de(&opts_de(&dir, Some(dir.clone()), PathBuf::new()));
        assert!(
            rust.contains("pub mod orfao {"),
            "o módulo órfão também vira `mod`:\n{rust}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t82_arquivo_unico_nao_ganha_mod_nenhum() {
        // O critério de aceite mais estreito da tarefa: programa de um
        // arquivo só emite **exatamente** o que emitia antes — sem `mod`
        // supérfluo, sem qualificação, com o shim chamando `titan_main` na
        // raiz. `arquivo_unico_emite_o_mesmo_rust_que_o_pipeline_direto`
        // (T80) prova a igualdade byte-a-byte sobre os cinco exemplos; aqui
        // ficam nomeadas as três formas que a T82 poderia ter introduzido.
        for exemplo in ["hello", "nucleo", "compostos", "dados", "lexer"] {
            let caminho = examples_dir().join(format!("{exemplo}.titan"));
            let out_dir = temp_out_dir(&format!("t82-unico-{exemplo}"));
            let rust = rust_de(&opts_de(&out_dir, None, caminho));

            assert!(
                !rust.contains("pub mod "),
                "'{exemplo}.titan' é arquivo único e não pode ganhar `mod`"
            );
            assert!(
                !rust.contains("crate::"),
                "'{exemplo}.titan' é arquivo único e não pode ganhar qualificação"
            );
            assert!(
                rust.contains("std::process::exit(titan_main(&mut args) as i32);"),
                "o shim do arquivo único tem de chamar 'titan_main' na raiz"
            );

            let _ = std::fs::remove_dir_all(&out_dir);
        }
    }

    // ------------------------------------------------------------------
    // T83 — dependências do build multi-módulo
    // ------------------------------------------------------------------

    /// As dependências do `Cargo.toml` de um projeto em disco, sem invocar
    /// o cargo: resolve o grafo e chama `collect_deps`. É o que separa o
    /// critério de aceite da T83 (o que entra no `Cargo.toml`) do custo de
    /// compilar de verdade cada capability.
    fn deps_de(opts: &Options) -> Vec<CrateDep> {
        let grafo = resolver_grafo(opts).unwrap_or_else(|e| panic!("o grafo resolve: {e}"));
        collect_deps(&grafo)
    }

    fn nomes(deps: &[CrateDep]) -> Vec<&'static str> {
        deps.iter().map(|d| d.name).collect()
    }

    #[test]
    fn t83_capability_importada_so_por_modulo_interno_entra_no_cargo_toml() {
        // O critério central da tarefa: quem faz `import texto` é
        // `util.titan`, e o principal não importa nada. Até a T82
        // `collect_deps` olhava só o principal, e o `titan-texto` ficava de
        // fora — o `main.rs` gerado chamaria `titan_texto::` sem a
        // dependência, e o erro chegaria em inglês, do rustc.
        let dir = projeto(
            "t83-interno",
            &[
                (
                    "src/util.titan",
                    "import texto\n\
                     function largura(s: string): integer\n    return texto.tamanho(s)\nend\n",
                ),
                ("src/main.titan", MAIN_VAZIA),
                ("titan.toml", &manifesto_de(&[("util", "src/util.titan")])),
            ],
        );

        let deps = deps_de(&opts_de(&dir, Some(dir.clone()), PathBuf::new()));

        assert_eq!(nomes(&deps), vec!["titan-runtime", "titan-texto"]);

        let toml = generate_cargo_toml("p", &deps);
        assert!(
            toml.contains("titan-texto = "),
            "o 'titan-texto' do módulo interno precisa estar no Cargo.toml:\n{toml}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t83_dois_modulos_importando_a_mesma_capability_geram_uma_entrada() {
        // Duas linhas `titan-texto = ...` em `[dependencies]` são um
        // `Cargo.toml` inválido; a união é por capability, não por módulo
        // que a importa.
        let dir = projeto(
            "t83-duplicada",
            &[
                (
                    "src/a.titan",
                    "import texto\n\
                     function la(s: string): integer\n    return texto.tamanho(s)\nend\n",
                ),
                (
                    "src/b.titan",
                    "import texto\n\
                     function lb(s: string): integer\n    return texto.tamanho(s)\nend\n",
                ),
                (
                    "src/main.titan",
                    "import texto\n\
                     function main(args: {string}): integer\n\
                     \x20   print(texto.de_inteiro(1))\n    return 0\nend\n",
                ),
                (
                    "titan.toml",
                    &manifesto_de(&[("a", "src/a.titan"), ("b", "src/b.titan")]),
                ),
            ],
        );

        let deps = deps_de(&opts_de(&dir, Some(dir.clone()), PathBuf::new()));

        assert_eq!(nomes(&deps), vec!["titan-runtime", "titan-texto"]);

        let toml = generate_cargo_toml("p", &deps);
        assert_eq!(
            toml.matches("titan-texto = ").count(),
            1,
            "o 'titan-texto' aparece uma vez só:\n{toml}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t83_capabilities_de_modulos_diferentes_se_somam() {
        // A união não é "a do principal ou a de um módulo": é a de todos.
        // Aqui cada vértice traz a sua, e as três têm de sair juntas.
        let dir = projeto(
            "t83-uniao",
            &[
                (
                    "src/leitura.titan",
                    "import io\n\
                     function ler(c: string): string\n    return io.ler_arquivo(c)\nend\n",
                ),
                (
                    "src/tabela.titan",
                    "import data\n\
                     function carregar(c: string): data.DataFrame\n\
                     \x20   return data.read_csv(c)\nend\n",
                ),
                (
                    "src/main.titan",
                    "import texto\n\
                     function main(args: {string}): integer\n\
                     \x20   print(texto.de_inteiro(1))\n    return 0\nend\n",
                ),
                (
                    "titan.toml",
                    &manifesto_de(&[
                        ("leitura", "src/leitura.titan"),
                        ("tabela", "src/tabela.titan"),
                    ]),
                ),
            ],
        );

        let deps = deps_de(&opts_de(&dir, Some(dir.clone()), PathBuf::new()));

        // A ordem é a topológica do grafo, e dentro de cada módulo a do
        // fonte — determinística, para o mesmo programa gerar sempre o
        // mesmo `Cargo.toml`. Aqui o principal não depende de ninguém, e a
        // DFS de `grafo::ordenar` começa por ele: o `texto` dele sai antes
        // dos órfãos `leitura` e `tabela`, que entram em ordem de
        // declaração no manifesto.
        assert_eq!(
            nomes(&deps),
            vec!["titan-runtime", "titan-texto", "titan-io", "titan-data"]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t83_programa_multi_modulo_sem_import_so_depende_do_titan_runtime() {
        // O contrapeso: a união não pode transformar "nenhum import" em
        // dependência nova. Três módulos, nenhum `import` de capability, e
        // o `Cargo.toml` continua com só o `titan-runtime`.
        let dir = projeto(
            "t83-sem-import",
            &[
                ("src/a.titan", "function fa(): integer\n    return 1\nend\n"),
                ("src/b.titan", "function fb(): integer\n    return 2\nend\n"),
                ("src/main.titan", MAIN_VAZIA),
                (
                    "titan.toml",
                    &manifesto_de(&[("a", "src/a.titan"), ("b", "src/b.titan")]),
                ),
            ],
        );

        let deps = deps_de(&opts_de(&dir, Some(dir.clone()), PathBuf::new()));

        assert_eq!(nomes(&deps), vec!["titan-runtime"]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t83_deps_do_arquivo_unico_seguem_vindo_do_proprio_arquivo() {
        // O caminho que a T80 precisa preservar: sem manifesto, o grafo tem
        // um vértice só, e percorrê-lo dá exatamente o que `collect_deps`
        // dava quando recebia o `Program` do principal.
        for (exemplo, esperadas) in [
            ("hello", vec!["titan-runtime"]),
            ("dados", vec!["titan-runtime", "titan-data"]),
        ] {
            let out_dir = temp_out_dir(&format!("t83-unico-{exemplo}"));
            let caminho = examples_dir().join(format!("{exemplo}.titan"));

            let deps = deps_de(&opts_de(&out_dir, None, caminho));

            assert_eq!(nomes(&deps), esperadas, "deps de '{exemplo}.titan'");

            let _ = std::fs::remove_dir_all(&out_dir);
        }
    }

    #[test]
    fn t83_build_real_de_modulo_interno_que_importa_capability() {
        // A prova de ponta a ponta da tarefa: o `Cargo.toml` gerado tem de
        // bastar para o cargo. `main` não importa nada; quem usa `texto` é
        // `util`, e sem a T83 esta build falharia no rustc.
        let dir = projeto(
            "t83-build",
            &[
                (
                    "src/util.titan",
                    "import texto\n\
                     function rotulo(n: integer): string\n\
                     \x20   return texto.de_inteiro(n)\nend\n",
                ),
                (
                    "src/main.titan",
                    "import util\n\
                     function main(args: {string}): integer\n\
                     \x20   print(util.rotulo(42))\n    return 0\nend\n",
                ),
                ("titan.toml", &manifesto_de(&[("util", "src/util.titan")])),
            ],
        );

        let mut opts = opts_de(&dir, Some(dir.clone()), PathBuf::new());
        opts.emit_rust = false;

        let binario = compile(&opts).unwrap_or_else(|e| panic!("esperava sucesso: {e}"));

        let toml = std::fs::read_to_string(dir.join("build/p/Cargo.toml"))
            .expect("lê o Cargo.toml gerado");
        assert!(
            toml.contains("titan-texto = "),
            "o Cargo.toml gerado precisa do 'titan-texto':\n{toml}"
        );

        let saida = executar(&binario);
        assert_eq!(String::from_utf8_lossy(&saida.stdout), "42\n");
        assert_eq!(saida.status.code(), Some(0));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
