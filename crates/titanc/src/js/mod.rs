//! Segundo alvo do `titanc` (Fase 7, Fatia 1): Titan → ECMAScript.
//!
//! Consome a mesma AST tipada do backend Rust ([`crate::codegen`]) e produz um
//! módulo ES que roda sobre o runtime `titan-cliente` (importado como `$`; as
//! regras de validação, como `$v`). As decisões são as do backend Rust,
//! traduzidas — o oráculo da T124 exige stdout idêntico:
//!
//! | Titan | JavaScript |
//! |---|---|
//! | `integer` | `Number` conferido por `$.inteiro` (faixa ±(2^53 − 1)) |
//! | `float` | `Number` (texto pelo `$.float_para_texto`, o `Display` do Rust) |
//! | `string` | `string` (`#s` em bytes UTF-8, ordem dos code points) |
//! | `nil` / `T?` vazio | `null` |
//! | `{T}` / `{K: V}` | `Array` / `Map` |
//! | `record R` | `class R`, construída com um objeto (`new R({x: 1})`) |
//! | `enum E` | `class E` com `variante` e `campos` |
//! | `value` | `$.Valor` (guarda o tipo, porque integer e float são o mesmo `Number`) |
//! | N > 1 retornos | `Array` |
//! | função `assincrona` (T116) | `async function` + `await` |
//! | função `falivel` (T116) | exceção (`$.ErroTitan`), que sobe até `$.executar` |
//!
//! **Semântica de valor (ADR 0006).** No JavaScript todo objeto é
//! referência; o Rust copia na atribuição. A regra é a mesma de
//! `precisa_clone`: um composto que sai de um **lugar** (`x`, `v[i]`,
//! `p.campo`) para outro slot é copiado com `$.clonar`. Argumento de
//! chamada **não** copia — é o `&mut` do ADR 0007, que no JavaScript a
//! referência já é. `enum` e `value` não copiam: o Titan não tem como
//! mutá-los por dentro, e as ligações do `match` copiam o que tiram deles.
//!
//! **Nomes.** O código gerado nunca cita um global do JavaScript (`Map`,
//! `Math`): tudo passa pelo runtime. Funções saem como `titan_<nome>`, como
//! no Rust; records e enums com o próprio nome. Um local que colide com
//! palavra reservada do JavaScript, com um tipo do programa ou com o prefixo
//! `titan_` ganha um `$` no fim (o Titan não aceita `$` em nome, então não há
//! colisão possível); um local que sombreia outro visível ganha `$2`, `$3`...
//! — no JavaScript, `let x = x + 1` num bloco interno lê o `x` novo (TDZ), e o
//! Titan quer o de fora.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use crate::ast::{Formato, Literal, Regra};
use crate::checker::{
    BinOp, Callee, CastKind, TypedExp, TypedExpKind, TypedForInKind, TypedLValue,
    TypedMultiValues, TypedPattern, TypedProgram, TypedStat, TypedTopLevel, UnOp,
};
use crate::efeitos::Efeitos;
use crate::types::Type;

const INDENT: &str = "  ";

/// O maior inteiro que o `Number` do JavaScript representa sem perda.
const MAXIMO_SEGURO: i64 = (1 << 53) - 1;

/// Um programa (ou parte dele) que o alvo JS não sabe traduzir. A mensagem
/// é em português e diz o que fazer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroJs {
    pub mensagem: String,
}

impl fmt::Display for ErroJs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Uma linha por erro, cada uma com o prefixo.
        let linhas: Vec<String> = self
            .mensagem
            .lines()
            .map(|l| format!("alvo JS: {l}"))
            .collect();
        write!(f, "{}", linhas.join("\n"))
    }
}

impl std::error::Error for ErroJs {}

/// Onde o JavaScript gerado vai rodar. Decide que capabilities existem
/// (seção 5.3 do plano): `io` precisa de sistema de arquivos, que o
/// navegador não tem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Plataforma {
    /// O cliente de uma aplicação: o padrão de `--alvo js`.
    #[default]
    Navegador,
    /// O `node`, para os testes e o oráculo Rust × JS (`--node`).
    Node,
}

/// Como o módulo gerado se liga ao resto.
#[derive(Debug, Clone)]
pub struct OpcoesJs<'a> {
    /// O diretório do runtime, como o `import` o escreve (`./titan`).
    pub runtime: &'a str,
    /// O módulo tem a `main` do programa e termina chamando `$.executar`.
    pub principal: bool,
    pub plataforma: Plataforma,
}

/// Um módulo Titan já checado, para [`gerar_modulos`].
#[derive(Debug, Clone)]
pub struct ModuloJs<'a> {
    /// O nome pelo qual os outros o importam; o arquivo é `<nome>.js`.
    pub nome: &'a str,
    pub programa: &'a TypedProgram,
    /// As capabilities que o fonte importa (`import io`), usadas ou não:
    /// uma que não existe na plataforma é recusada mesmo sem uso.
    pub capabilities: Vec<String>,
}

/// Um arquivo gerado: o caminho é relativo ao diretório dos módulos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArquivoJs {
    pub caminho: String,
    pub conteudo: String,
}

/// Palavras que o JavaScript não aceita como nome de variável num módulo
/// (modo estrito), mais os poucos globais que o próprio código gerado
/// precisa enxergar.
const RESERVADAS: &[&str] = &[
    "arguments", "await", "break", "case", "catch", "class", "const", "continue", "debugger",
    "default", "delete", "do", "else", "enum", "eval", "export", "extends", "false", "finally",
    "for", "function", "if", "implements", "import", "in", "instanceof", "interface", "let",
    "new", "null", "package", "private", "protected", "public", "return", "static", "super",
    "switch", "this", "throw", "true", "try", "typeof", "undefined", "var", "void", "while",
    "with", "yield", "NaN", "Infinity",
];

/// Gera o módulo ES de um programa de arquivo único.
pub fn gerar_unico(program: &TypedProgram, opcoes: &OpcoesJs) -> Result<String, ErroJs> {
    let modulo = ModuloJs {
        nome: "principal",
        programa: program,
        capabilities: Vec::new(),
    };
    let mut g = Gerador::novo(std::slice::from_ref(&modulo), opcoes.plataforma);
    let texto = g.modulo(&modulo, opcoes.principal, opcoes.runtime);
    if !g.erros.is_empty() {
        return Err(ErroJs {
            mensagem: g.erros.join("\n"),
        });
    }
    Ok(texto)
}

/// O cliente de um servidor (T139): os módulos da fatia ([`fatia`]), para o
/// navegador, sem `main` e com a descrição JSON das classes, porque as
/// props de uma tela chegam em JSON.
pub fn gerar_cliente(modulos: &[ModuloJs]) -> Result<Vec<ArquivoJs>, ErroJs> {
    gerar(modulos, None, Plataforma::Navegador, true)
}

/// Gera um módulo ES por módulo Titan (T123), todos no mesmo diretório, com
/// o runtime em `./titan/`. `modulos` vem na ordem topológica do grafo;
/// `principal` é o índice do que tem a `main`. Os erros de todos os módulos
/// saem juntos, prefixados pelo módulo quando há mais de um.
pub fn gerar_modulos(
    modulos: &[ModuloJs],
    principal: usize,
    plataforma: Plataforma,
) -> Result<Vec<ArquivoJs>, ErroJs> {
    gerar(modulos, Some(principal), plataforma, false)
}

fn gerar(
    modulos: &[ModuloJs],
    principal: Option<usize>,
    plataforma: Plataforma,
    com_json: bool,
) -> Result<Vec<ArquivoJs>, ErroJs> {
    let mut g = Gerador::novo(modulos, plataforma);
    g.usa_json |= com_json;
    let mut arquivos = Vec::new();
    let mut erros = Vec::new();
    for (i, modulo) in modulos.iter().enumerate() {
        let conteudo = g.modulo(modulo, Some(i) == principal, "./titan");
        for erro in g.erros.drain(..) {
            if modulos.len() > 1 {
                erros.push(format!("em '{}': {erro}", modulo.nome));
            } else {
                erros.push(erro);
            }
        }
        arquivos.push(ArquivoJs {
            caminho: format!("{}.js", modulo.nome),
            conteudo,
        });
    }
    if erros.is_empty() {
        Ok(arquivos)
    } else {
        Err(ErroJs {
            mensagem: erros.join("\n"),
        })
    }
}

struct Gerador {
    plataforma: Plataforma,
    /// Campos de cada record do programa, na ordem da declaração.
    records: HashMap<String, Vec<(String, Type)>>,
    /// Nomes de record e enum de **todos** os módulos: um local com um desses
    /// nomes sombrearia a classe importada.
    tipos: HashSet<String>,
    /// O módulo que declara cada record/enum. Num nome repetido entre
    /// módulos vale o primeiro da ordem topológica, como no backend Rust
    /// (`qualificacao_de`).
    origens: HashMap<String, String>,
    /// (módulo, função) → efeitos.
    efeitos_funcs: HashMap<(String, String), Efeitos>,
    efeitos_metodos: HashMap<(String, String), Efeitos>,
    validaveis: HashSet<String>,
    /// Algum módulo usa `json`: as classes levam a descrição do tipo.
    usa_json: bool,
    erros: Vec<String>,
    // ---- estado do módulo sendo emitido ----
    modulo_atual: String,
    classes_locais: HashSet<String>,
    classes_usadas: BTreeSet<String>,
    modulos_usados: BTreeSet<String>,
    capabilities_usadas: BTreeSet<String>,
    capabilities_recusadas: HashSet<String>,
    usa_validacao: bool,
    /// O módulo chama uma função do `json` além de `codifica`: importa o
    /// `json.js` inteiro, e não só o `codifica.js` (T142).
    json_le: bool,
    /// O módulo usa `decimal` (T146): importa o `decimal.js` como `$d`.
    usa_decimal: bool,
    /// O módulo escreve ou lê `data`/`data_hora` em texto (T147): importa o
    /// `datas.js` como `$h`. As datas são `Number`, e a comparação não
    /// precisa dele.
    usa_datas: bool,
    /// Os campos `privado` de cada modelo (T148), que ficam fora do JSON.
    privados: HashMap<String, HashSet<String>>,
    // ---- estado da função sendo emitida ----
    /// Nome Titan → nome JS, um mapa por bloco aberto.
    escopos: Vec<HashMap<String, String>>,
    contador: usize,
    assincrona: bool,
    /// O comando sendo emitido chama quem usa o estado (T126): a leitura de
    /// uma variável de módulo composta sai como cópia, como no Rust.
    copia_estado: bool,
}

impl Gerador {
    fn novo(modulos: &[ModuloJs], plataforma: Plataforma) -> Self {
        let mut g = Gerador {
            plataforma,
            records: HashMap::new(),
            tipos: HashSet::new(),
            origens: HashMap::new(),
            efeitos_funcs: HashMap::new(),
            efeitos_metodos: HashMap::new(),
            validaveis: HashSet::new(),
            usa_json: false,
            erros: Vec::new(),
            modulo_atual: String::new(),
            classes_locais: HashSet::new(),
            classes_usadas: BTreeSet::new(),
            modulos_usados: BTreeSet::new(),
            capabilities_usadas: BTreeSet::new(),
            capabilities_recusadas: HashSet::new(),
            usa_validacao: false,
            json_le: false,
            usa_decimal: false,
            usa_datas: false,
            privados: HashMap::new(),
            escopos: Vec::new(),
            contador: 0,
            assincrona: false,
            copia_estado: false,
        };
        let programas: Vec<&TypedProgram> = modulos.iter().map(|m| m.programa).collect();
        g.usa_json = crate::codegen::usa_json(&programas);
        for modulo in modulos {
            for top in modulo.programa {
                match top {
                    TypedTopLevel::Record {
                        name,
                        fields,
                        validavel,
                        ..
                    } => {
                        g.records.entry(name.clone()).or_insert_with(|| fields.clone());
                        g.tipos.insert(name.clone());
                        g.origens
                            .entry(name.clone())
                            .or_insert_with(|| modulo.nome.to_string());
                        if *validavel {
                            g.validaveis.insert(name.clone());
                        }
                    }
                    TypedTopLevel::Enum { name, .. } => {
                        g.tipos.insert(name.clone());
                        g.origens
                            .entry(name.clone())
                            .or_insert_with(|| modulo.nome.to_string());
                    }
                    TypedTopLevel::Func { name, inferido, .. } => {
                        g.efeitos_funcs.insert(
                            (modulo.nome.to_string(), name.clone()),
                            inferido.efeitos,
                        );
                    }
                    TypedTopLevel::Method {
                        record,
                        name,
                        inferido,
                        ..
                    } => {
                        g.efeitos_metodos
                            .insert((record.clone(), name.clone()), inferido.efeitos);
                    }
                    TypedTopLevel::Modelo { meta, .. } => {
                        let privados = meta
                            .colunas
                            .iter()
                            .filter(|c| c.privado)
                            .map(|c| c.campo.clone())
                            .collect();
                        g.privados.insert(meta.nome.clone(), privados);
                    }
                    TypedTopLevel::ForeignFunc { .. }
                    | TypedTopLevel::Var { .. }
                    | TypedTopLevel::Rotas { .. }
                    | TypedTopLevel::Tarefas { .. } => {}
                }
            }
        }
        g
    }

    /// Um módulo inteiro: os imports (decididos depois do corpo, que é o que
    /// diz o que foi usado) e o corpo.
    fn modulo(&mut self, modulo: &ModuloJs, principal: bool, runtime: &str) -> String {
        self.modulo_atual = modulo.nome.to_string();
        self.classes_locais = modulo
            .programa
            .iter()
            .filter_map(|top| match top {
                TypedTopLevel::Record { name, .. } | TypedTopLevel::Enum { name, .. } => {
                    Some(name.clone())
                }
                _ => None,
            })
            .collect();
        self.classes_usadas.clear();
        self.modulos_usados.clear();
        self.capabilities_usadas.clear();
        self.json_le = false;
        self.usa_decimal = false;
        self.usa_datas = false;
        for capability in &modulo.capabilities {
            self.confere_capability(capability);
        }
        self.usa_validacao = modulo.programa.iter().any(|top| {
            matches!(top, TypedTopLevel::Record { validavel: true, .. })
        });
        let corpo = self.programa(modulo.programa, principal);

        let mut out = String::from("// Gerado pelo titanc (alvo JS). Não edite.\n");
        out.push_str(&format!("import * as $ from \"{runtime}/nucleo.js\";\n"));
        if self.usa_validacao {
            out.push_str(&format!("import * as $v from \"{runtime}/validacao.js\";\n"));
        }
        if self.usa_decimal {
            out.push_str(&format!("import * as $d from \"{runtime}/decimal.js\";\n"));
        }
        if self.usa_datas {
            out.push_str(&format!("import * as $h from \"{runtime}/datas.js\";\n"));
        }
        for capability in &self.capabilities_usadas {
            // Só `json.codifica`: o leitor do `json.js` (13 KB com gzip) não
            // vai ao navegador à toa.
            let arquivo = if capability == "json" && !self.json_le { "codifica" } else { capability.as_str() };
            out.push_str(&format!(
                "import * as $c_{capability} from \"{runtime}/{arquivo}.js\";\n"
            ));
        }
        for usado in &self.modulos_usados {
            out.push_str(&format!("import * as $m_{usado} from \"./{usado}.js\";\n"));
        }
        let mut por_origem: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for classe in &self.classes_usadas {
            if self.classes_locais.contains(classe) {
                continue;
            }
            if let Some(origem) = self.origens.get(classe) {
                por_origem.entry(origem).or_default().push(classe);
            }
        }
        for (origem, classes) in por_origem {
            out.push_str(&format!(
                "import {{ {} }} from \"./{origem}.js\";\n",
                classes.join(", ")
            ));
        }
        out.push('\n');
        out.push_str(&corpo);
        out
    }

    /// A capability existe nesta plataforma? Recusa (uma vez por módulo)
    /// as que não existem, com o motivo.
    fn confere_capability(&mut self, capability: &str) -> bool {
        let motivo = match capability {
            "texto" | "json" | "tempo" | "decimal" | "idioma" | "formata" => return true,
            "io" if self.plataforma == Plataforma::Node => return true,
            "io" => "a capability 'io' lê e grava arquivos, e o navegador não tem sistema de \
                     arquivos: no alvo JS ela só existe para o Node (`--node`, usado nos testes)."
                .to_string(),
            "data" => "a capability 'data' (DataFrame, sobre o Polars) só existe no alvo Rust; \
                       no cliente, peça os dados ao servidor."
                .to_string(),
            "web" => "a capability 'web' (requisição e resposta HTTP) é do servidor e só existe \
                      no alvo Rust."
                .to_string(),
            "sessao" => "a capability 'sessao' é a sessão de uma requisição ao servidor, e só \
                         existe no alvo Rust: no navegador, peça ao servidor o que precisa dela."
                .to_string(),
            "senha" | "token" | "limite" => format!(
                "a capability '{capability}' é da autenticação, que mora no servidor, e só \
                 existe no alvo Rust: o navegador manda o formulário, e o servidor confere."
            ),
            "arquivos" => "a capability 'arquivos' guarda e serve os arquivos enviados, que ficam \
                           com o servidor, e só existe no alvo Rust: no navegador, o endereço de \
                           uma rota que os serve."
                .to_string(),
            "email" => "a capability 'email' fala com o servidor de e-mail, com a senha dele, e só \
                        existe no alvo Rust: no navegador, chame uma rota que envia."
                .to_string(),
            "oidc" => "a capability 'oidc' troca o código pela identidade com o segredo do servidor, e só \
                       existe no alvo Rust: no navegador, um link para a rota que chama `oidc.inicia`."
                .to_string(),
            "cache" => "a capability 'cache' guarda na memória do servidor, e só existe no alvo Rust: o \
                        navegador recebe os dados prontos."
                .to_string(),
            "teste" => "a capability 'teste' é dos testes de testes/, que o `titan testar` roda no servidor, e \
                        só existe no alvo Rust."
                .to_string(),
            outra => format!("a capability '{outra}' ainda não existe no alvo JS."),
        };
        if self.capabilities_recusadas.insert(format!("{}:{capability}", self.modulo_atual)) {
            self.erro(motivo);
        }
        false
    }

    fn erro(&mut self, mensagem: impl Into<String>) {
        self.erros.push(mensagem.into());
    }

    // ---- nomes ---------------------------------------------------------

    fn escapa(&self, nome: &str) -> String {
        if RESERVADAS.contains(&nome) || self.tipos.contains(nome) || nome.starts_with("titan_") {
            format!("{nome}$")
        } else {
            nome.to_string()
        }
    }

    /// Declara `nome` no bloco atual e devolve o nome JS. Um nome visível
    /// (do mesmo bloco ou de fora) nunca é reaproveitado: no mesmo bloco o
    /// `let` repetido é erro de sintaxe, e de fora o inicializador leria o
    /// nome novo (TDZ).
    fn declara(&mut self, nome: &str) -> String {
        let base = self.escapa(nome);
        let mut js = base.clone();
        let mut n = 1;
        while self.escopos.iter().any(|e| e.values().any(|v| *v == js)) {
            n += 1;
            js = format!("{base}${n}");
        }
        if let Some(escopo) = self.escopos.last_mut() {
            escopo.insert(nome.to_string(), js.clone());
        }
        js
    }

    fn nome(&self, nome: &str) -> String {
        self.escopos
            .iter()
            .rev()
            .find_map(|e| e.get(nome).cloned())
            .unwrap_or_else(|| self.escapa(nome))
    }

    fn temporario(&mut self) -> String {
        self.contador += 1;
        format!("${}", self.contador)
    }

    fn abre(&mut self) {
        self.escopos.push(HashMap::new());
    }

    fn fecha(&mut self) {
        self.escopos.pop();
    }

    // ---- topo ------------------------------------------------------------

    fn programa(&mut self, program: &TypedProgram, principal: bool) -> String {
        let mut out = String::new();
        // Métodos agrupados pelo record: viram `static` dentro da classe.
        let mut metodos: HashMap<&str, Vec<&TypedTopLevel>> = HashMap::new();
        for top in program {
            if let TypedTopLevel::Method { record, .. } = top {
                metodos.entry(record.as_str()).or_default().push(top);
            }
        }
        let mut tem_main = false;
        let mut vars = Vec::new();
        for top in program {
            match top {
                TypedTopLevel::Var {
                    name, ty, value, ..
                } => vars.push((name, ty, value)),
                TypedTopLevel::Record {
                    name,
                    fields,
                    regras,
                    validavel,
                    ..
                } => {
                    let ms = metodos.remove(name.as_str()).unwrap_or_default();
                    self.classe_record(&mut out, name, fields, regras, *validavel, &ms);
                }
                TypedTopLevel::Enum { name, variants, .. } => {
                    out.push_str(&format!(
                        "export class {name} {{\n{INDENT}constructor(variante, campos) {{\n\
                         {INDENT}{INDENT}this.variante = variante;\n\
                         {INDENT}{INDENT}this.campos = campos;\n{INDENT}}}\n"
                    ));
                    if self.usa_json {
                        let vs: Vec<String> = variants
                            .iter()
                            .map(|(v, tipos)| {
                                let ts: Vec<String> =
                                    tipos.iter().map(|t| self.tipo_json(t)).collect();
                                format!("[{}, [{}]]", texto_js(v), ts.join(", "))
                            })
                            .collect();
                        out.push_str(&format!(
                            "\n{INDENT}static $json = {{ nome: {}, variantes: [{}] }};\n",
                            texto_js(name),
                            vs.join(", ")
                        ));
                    }
                    out.push_str("}\n\n");
                }
                TypedTopLevel::Func {
                    islocal,
                    name,
                    params,
                    body,
                    inferido,
                    ..
                } => {
                    if name == "main" {
                        tem_main = true;
                    }
                    let exporta = if *islocal { "" } else { "export " };
                    let assincrona = if inferido.efeitos.assincrono {
                        "async "
                    } else {
                        ""
                    };
                    let cabecalho = format!("{exporta}{assincrona}function titan_{name}");
                    self.funcao(&mut out, 0, &cabecalho, None, params, body, inferido.efeitos);
                    out.push('\n');
                }
                TypedTopLevel::Method { .. } => {}
                TypedTopLevel::ForeignFunc { name, .. } => self.erro(format!(
                    "`foreign function {name}` chama código C, que não existe no navegador; \
                     use-a só em módulos do servidor."
                )),
                TypedTopLevel::Rotas { .. } => self.erro(
                    "um programa com 'rotas' é um servidor, e só existe no alvo Rust até a \
                     Fatia 3 do Titan Web (quando as telas ganham o build do cliente).",
                ),
                // As tarefas só existem com as rotas, que já dão o erro.
                TypedTopLevel::Tarefas { .. } => {}
                // Os metadados do banco não vão ao navegador.
                TypedTopLevel::Modelo { .. } => {}
            }
        }
        // Variáveis de módulo (T126) depois das classes, que o valor inicial
        // pode construir (uma `class` não é içada como uma `function`).
        for (nome, ty, valor) in vars {
            let v = self.slot(ty, valor);
            out.push_str(&format!("let $e_{nome} = {v};\n\n"));
        }
        if principal && tem_main {
            out.push_str("await $.executar(titan_main);\n");
        }
        out
    }

    fn classe_record(
        &mut self,
        out: &mut String,
        name: &str,
        fields: &[(String, Type)],
        regras: &[Vec<Regra>],
        validavel: bool,
        metodos: &[&TypedTopLevel],
    ) {
        out.push_str(&format!("export class {name} {{\n"));
        out.push_str(&format!("{INDENT}constructor(c) {{\n"));
        for (campo, _) in fields {
            let c = campo_js(campo);
            out.push_str(&format!("{INDENT}{INDENT}this.{c} = c.{c};\n"));
        }
        out.push_str(&format!("{INDENT}}}\n"));
        // A descrição para o `json.js` (T123): nome no JSON, propriedade,
        // tipo e o `padrao` (T118) que preenche o campo ausente.
        if self.usa_json {
            out.push_str(&format!("\n{INDENT}static $json = {{\n"));
            out.push_str(&format!("{INDENT}{INDENT}nome: {},\n", texto_js(name)));
            out.push_str(&format!("{INDENT}{INDENT}campos: [\n"));
            for (i, (campo, ty)) in fields.iter().enumerate() {
                let tipo = self.tipo_json(ty);
                // A relação ausente é a não carregada (T148), como o
                // `#[serde(default)]` do Rust.
                let padrao = if matches!(ty, Type::Relacao { .. }) {
                    "() => undefined".to_string()
                } else {
                    regras
                        .get(i)
                        .and_then(|r| crate::regras::padrao(r))
                        .map_or("null".to_string(), |v| format!("() => {}", literal_js(v)))
                };
                // O quinto item marca o campo `privado` (T148): o `codifica`
                // o deixa de fora e as props o aceitam ausente.
                let privado = if self.privados.get(name).is_some_and(|p| p.contains(campo)) {
                    ", true"
                } else {
                    ""
                };
                out.push_str(&format!(
                    "{INDENT}{INDENT}{INDENT}[{}, {}, {tipo}, {padrao}{privado}],\n",
                    texto_js(campo),
                    texto_js(&campo_js(campo))
                ));
            }
            out.push_str(&format!("{INDENT}{INDENT}],\n{INDENT}}};\n"));
        }
        for top in metodos {
            let TypedTopLevel::Method {
                name: metodo,
                estatico,
                params,
                body,
                inferido,
                ..
            } = top
            else {
                continue;
            };
            out.push('\n');
            let assincrona = if inferido.efeitos.assincrono {
                "async "
            } else {
                ""
            };
            let cabecalho = format!("{INDENT}static {assincrona}titan_{metodo}");
            let receptor = if *estatico { None } else { Some(name) };
            self.funcao(out, 1, &cabecalho, receptor, params, body, inferido.efeitos);
        }
        if validavel {
            out.push('\n');
            self.validar(out, fields, regras);
        }
        out.push_str("}\n\n");
    }

    /// Uma função ou método: `cabecalho` já traz `function titan_f` ou
    /// `static titan_m`; `receptor` é o record do `self`.
    #[allow(clippy::too_many_arguments)]
    fn funcao(
        &mut self,
        out: &mut String,
        depth: usize,
        cabecalho: &str,
        receptor: Option<&str>,
        params: &[(String, Type)],
        body: &TypedStat,
        efeitos: Efeitos,
    ) {
        self.escopos.clear();
        self.contador = 0;
        self.assincrona = efeitos.assincrono;
        self.abre();
        let mut nomes = Vec::new();
        if receptor.is_some() {
            nomes.push(self.declara("self"));
        }
        for (p, _) in params {
            nomes.push(self.declara(p));
        }
        out.push_str(&format!("{cabecalho}({}) {{\n", nomes.join(", ")));
        self.corpo(out, body, depth + 1);
        out.push_str(&INDENT.repeat(depth));
        out.push_str("}\n");
        self.fecha();
    }

    // ---- comandos ----------------------------------------------------------

    /// Os comandos de um bloco, num escopo novo, sem as chaves.
    fn corpo(&mut self, out: &mut String, stat: &TypedStat, depth: usize) {
        self.abre();
        match stat {
            TypedStat::Block { stats, .. } => {
                for s in stats {
                    self.comando(out, s, depth);
                }
            }
            outro => self.comando(out, outro, depth),
        }
        self.fecha();
    }

    fn linha(out: &mut String, depth: usize, texto: &str) {
        out.push_str(&INDENT.repeat(depth));
        out.push_str(texto);
        out.push('\n');
    }

    /// Os efeitos de quem uma chamada alcança (T126).
    fn efeitos_de(&self, callee: &Callee) -> Efeitos {
        match callee {
            Callee::Direct(nome) => self
                .efeitos_funcs
                .get(&(self.modulo_atual.clone(), nome.clone()))
                .copied()
                .unwrap_or(Efeitos::NENHUM),
            Callee::Module { module, name } => match crate::capabilities::lookup_module(module) {
                Some(c) => c.find_function(name).map_or(Efeitos::NENHUM, |f| f.efeitos),
                None => self
                    .efeitos_funcs
                    .get(&(module.clone(), name.clone()))
                    .copied()
                    .unwrap_or(Efeitos::NENHUM),
            },
            Callee::RecordMethod { record, name, .. } | Callee::Static { record, name } => self
                .efeitos_metodos
                .get(&(record.clone(), name.clone()))
                .copied()
                .unwrap_or(Efeitos::NENHUM),
            Callee::Foreign(_) | Callee::Method { .. } => Efeitos::NENHUM,
        }
    }

    fn comando(&mut self, out: &mut String, stat: &TypedStat, depth: usize) {
        let com_estado = crate::efeitos::chamadas_diretas(stat)
            .into_iter()
            .any(|c| self.efeitos_de(c).estado);
        let anterior = std::mem::replace(&mut self.copia_estado, com_estado);
        self.comando_cru(out, stat, depth);
        self.copia_estado = anterior;
    }

    fn comando_cru(&mut self, out: &mut String, stat: &TypedStat, depth: usize) {
        match stat {
            TypedStat::Block { .. } => {
                Self::linha(out, depth, "{");
                self.corpo(out, stat, depth + 1);
                Self::linha(out, depth, "}");
            }
            TypedStat::Decl {
                name, ty, value, ..
            } => {
                // O valor antes do nome: `local x = x + 1` lê o `x` de fora.
                let valor = self.slot(ty, value);
                let js = self.declara(name);
                Self::linha(out, depth, &format!("let {js} = {valor};"));
            }
            TypedStat::DeclMulti {
                targets, values, ..
            } => {
                let temporarios = self.valores_multi(out, values, targets.len(), depth);
                for (alvo, temporario) in targets.iter().zip(&temporarios) {
                    let js = self.declara(&alvo.name);
                    Self::linha(out, depth, &format!("let {js} = {temporario};"));
                }
            }
            TypedStat::AssignMulti {
                targets, values, ..
            } => {
                let temporarios = self.valores_multi(out, values, targets.len(), depth);
                // Os índices dos alvos também são lidos antes de qualquer
                // escrita (`i, w[i] = 2, 999` usa o `i` de antes).
                let mut indices = Vec::new();
                for alvo in targets {
                    if let TypedLValue::Index { index, .. } = alvo {
                        let t = self.temporario();
                        let i = self.exp(index);
                        Self::linha(out, depth, &format!("const {t} = {i};"));
                        indices.push(Some(t));
                    } else {
                        indices.push(None);
                    }
                }
                for ((alvo, temporario), indice) in targets.iter().zip(&temporarios).zip(&indices)
                {
                    let texto = self.atribuicao(alvo, temporario, indice.as_deref());
                    Self::linha(out, depth, &texto);
                }
            }
            // Num lugar dentro de uma variável de módulo (T126), a ordem do
            // Rust: o índice, o valor e só então o lugar — a chamada no valor
            // pode trocar a variável, e a escrita vai para a nova, como lá.
            TypedStat::Assign { target, value, .. }
                if matches!(target, TypedLValue::Index { base, .. } | TypedLValue::Field { base, .. } if raiz_e_modvar(base)) =>
            {
                let indice = match target {
                    TypedLValue::Index { index, .. } => {
                        let t = self.temporario();
                        let i = self.slot(&index.ty, index);
                        Self::linha(out, depth, &format!("const {t} = {i};"));
                        Some(t)
                    }
                    _ => None,
                };
                let t = self.temporario();
                let valor = self.slot(&value.ty, value);
                Self::linha(out, depth, &format!("const {t} = {valor};"));
                let texto = self.atribuicao(target, &t, indice.as_deref());
                Self::linha(out, depth, &texto);
            }
            TypedStat::Assign { target, value, .. } => {
                let valor = self.slot(&value.ty, value);
                let texto = self.atribuicao(target, &valor, None);
                Self::linha(out, depth, &texto);
            }
            TypedStat::Call { call, .. } => {
                let e = self.exp(call);
                Self::linha(out, depth, &format!("{e};"));
            }
            TypedStat::Return { exps, .. } => {
                let texto = match exps.as_slice() {
                    [] => "return;".to_string(),
                    [v] => format!("return {};", self.slot(&v.ty, v)),
                    varios => {
                        let partes: Vec<String> =
                            varios.iter().map(|v| self.slot(&v.ty, v)).collect();
                        format!("return [{}];", partes.join(", "))
                    }
                };
                Self::linha(out, depth, &texto);
            }
            TypedStat::If {
                thens, elsestat, ..
            } => {
                let mut primeiro = true;
                for then in thens {
                    let c = self.condicao(&then.condition);
                    if primeiro {
                        Self::linha(out, depth, &format!("if ({c}) {{"));
                        primeiro = false;
                    } else {
                        Self::linha(out, depth, &format!("}} else if ({c}) {{"));
                    }
                    self.corpo(out, &then.block, depth + 1);
                }
                if let Some(els) = elsestat {
                    Self::linha(out, depth, "} else {");
                    self.corpo(out, els, depth + 1);
                }
                Self::linha(out, depth, "}");
            }
            TypedStat::While {
                condition, block, ..
            } => {
                let c = self.condicao(condition);
                Self::linha(out, depth, &format!("while ({c}) {{"));
                self.corpo(out, block, depth + 1);
                Self::linha(out, depth, "}");
            }
            // Como no Rust: corpo e condição no mesmo bloco (o `until` vê os
            // `local` do corpo), e `continue` volta ao topo sem testar.
            TypedStat::Repeat {
                block, condition, ..
            } => {
                Self::linha(out, depth, "for (;;) {");
                self.abre();
                if let TypedStat::Block { stats, .. } = block.as_ref() {
                    for s in stats {
                        self.comando(out, s, depth + 1);
                    }
                } else {
                    self.comando(out, block, depth + 1);
                }
                let c = self.condicao(condition);
                self.fecha();
                Self::linha(out, depth + 1, &format!("if ({c}) break;"));
                Self::linha(out, depth, "}");
            }
            // O template do Rust (ADR 0022): incremento no topo, pulado na
            // primeira volta, para o `continue` passar por ele.
            TypedStat::For {
                name,
                ty,
                start,
                finish,
                inc,
                block,
                ..
            } => {
                let inicio = self.exp(start);
                let fim_v = self.exp(finish);
                let inc_v = self.exp(inc);
                let (fim, passo, asc, primeira) = (
                    self.temporario(),
                    self.temporario(),
                    self.temporario(),
                    self.temporario(),
                );
                Self::linha(out, depth, "{");
                self.abre();
                let var = self.declara(name);
                let d = depth + 1;
                Self::linha(out, d, &format!("let {var} = {inicio};"));
                Self::linha(out, d, &format!("const {fim} = {fim_v};"));
                Self::linha(out, d, &format!("const {passo} = {inc_v};"));
                Self::linha(out, d, &format!("const {asc} = {passo} > 0;"));
                Self::linha(out, d, &format!("let {primeira} = true;"));
                Self::linha(out, d, "for (;;) {");
                Self::linha(out, d + 1, &format!("if ({primeira}) {{"));
                Self::linha(out, d + 2, &format!("{primeira} = false;"));
                Self::linha(out, d + 1, "} else {");
                let soma = if *ty == Type::Integer {
                    format!("{var} = $.inteiro({var} + {passo});")
                } else {
                    format!("{var} += {passo};")
                };
                Self::linha(out, d + 2, &soma);
                Self::linha(out, d + 1, "}");
                Self::linha(
                    out,
                    d + 1,
                    &format!(
                        "if (!(({asc} && {var} <= {fim}) || (!{asc} && {var} >= {fim}))) break;"
                    ),
                );
                self.corpo(out, block, d + 1);
                Self::linha(out, d, "}");
                self.fecha();
                Self::linha(out, depth, "}");
            }
            // `for`-in: o nome do laço é uma cópia (ADR 0006/0024).
            TypedStat::ForIn {
                kind,
                container,
                block,
                ..
            } => {
                // Sobre uma variável de módulo (T126), uma cópia, como no
                // Rust: o corpo pode chamar quem a troca.
                let base = if raiz_e_modvar(container) {
                    format!("$.clonar({})", self.exp(container))
                } else {
                    self.exp(container)
                };
                match kind {
                    TypedForInKind::Array { name, elem_ty } => {
                        let e = self.temporario();
                        Self::linha(out, depth, &format!("for (const {e} of {base}) {{"));
                        self.abre();
                        let js = self.declara(name);
                        let valor = copia_se_preciso(elem_ty, &e);
                        Self::linha(out, depth + 1, &format!("let {js} = {valor};"));
                        self.corpo(out, block, depth + 1);
                        self.fecha();
                    }
                    TypedForInKind::Map {
                        key_name,
                        value_name,
                        value_ty,
                        ..
                    } => {
                        let (k, v) = (self.temporario(), self.temporario());
                        Self::linha(out, depth, &format!("for (const [{k}, {v}] of {base}) {{"));
                        self.abre();
                        let jk = self.declara(key_name);
                        let jv = self.declara(value_name);
                        Self::linha(out, depth + 1, &format!("let {jk} = {k};"));
                        let valor = copia_se_preciso(value_ty, &v);
                        Self::linha(out, depth + 1, &format!("let {jv} = {valor};"));
                        self.corpo(out, block, depth + 1);
                        self.fecha();
                    }
                }
                Self::linha(out, depth, "}");
            }
            TypedStat::Break { .. } => Self::linha(out, depth, "break;"),
            TypedStat::Continue { .. } => Self::linha(out, depth, "continue;"),
            // Cadeia de `if`, e não `switch`: um `break` dentro do braço tem
            // de sair do laço de fora, e no `switch` ele sairia do `switch`.
            TypedStat::Match { exp, arms, .. } => {
                let escrutinado = self.exp(exp);
                let m = self.temporario();
                Self::linha(out, depth, "{");
                Self::linha(out, depth + 1, &format!("const {m} = {escrutinado};"));
                let mut primeiro = true;
                for arm in arms {
                    let teste = match &arm.pattern {
                        TypedPattern::Variant { name, .. } => {
                            Some(format!("{m}.variante === {}", texto_js(name)))
                        }
                        TypedPattern::Wildcard { .. } => None,
                    };
                    let abertura = match (&teste, primeiro) {
                        (Some(t), true) => format!("if ({t}) {{"),
                        (Some(t), false) => format!("}} else if ({t}) {{"),
                        (None, true) => "{".to_string(),
                        (None, false) => "} else {".to_string(),
                    };
                    Self::linha(out, depth + 1, &abertura);
                    primeiro = false;
                    self.abre();
                    self.ligacoes(out, &arm.pattern, &m, depth + 2);
                    self.corpo(out, &arm.body, depth + 2);
                    self.fecha();
                }
                if !primeiro {
                    Self::linha(out, depth + 1, "}");
                }
                Self::linha(out, depth, "}");
            }
        }
    }

    /// Os campos que um braço de `match` liga, copiados quando compostos.
    fn ligacoes(&mut self, out: &mut String, pattern: &TypedPattern, m: &str, depth: usize) {
        let TypedPattern::Variant { fields, .. } = pattern else {
            return;
        };
        for (i, (nome, ty)) in fields.iter().enumerate() {
            if nome == "_" {
                continue;
            }
            let js = self.declara(nome);
            let valor = copia_se_preciso(ty, &format!("{m}.campos[{i}]"));
            Self::linha(out, depth, &format!("let {js} = {valor};"));
        }
    }

    /// `local a, b = ...` e `a, b = ...`: todos os valores vão para
    /// temporários antes de qualquer escrita.
    fn valores_multi(
        &mut self,
        out: &mut String,
        values: &TypedMultiValues,
        n: usize,
        depth: usize,
    ) -> Vec<String> {
        match values {
            TypedMultiValues::Call(call) => {
                let t = self.temporario();
                let e = self.exp(call);
                Self::linha(out, depth, &format!("const {t} = {e};"));
                (0..n).map(|i| format!("{t}[{i}]")).collect()
            }
            TypedMultiValues::List(exps) => {
                let mut ts = Vec::new();
                for e in exps {
                    let t = self.temporario();
                    let v = self.slot(&e.ty, e);
                    Self::linha(out, depth, &format!("const {t} = {v};"));
                    ts.push(t);
                }
                ts
            }
        }
    }

    fn atribuicao(&mut self, alvo: &TypedLValue, valor: &str, indice: Option<&str>) -> String {
        match alvo {
            TypedLValue::Name(nome) => format!("{} = {valor};", self.nome(nome)),
            TypedLValue::ModVar(nome) => format!("$e_{nome} = {valor};"),
            // O lugar da escrita é o próprio, nunca a cópia das leituras.
            _ if self.copia_estado => {
                self.copia_estado = false;
                let texto = self.atribuicao(alvo, valor, indice);
                self.copia_estado = true;
                texto
            }
            TypedLValue::Field { base, name } => {
                format!("{}.{} = {valor};", self.exp(base), campo_js(name))
            }
            TypedLValue::Index { base, index } => {
                let b = self.exp(base);
                let i = match indice {
                    Some(t) => t.to_string(),
                    None => self.exp(index),
                };
                match &base.ty {
                    Type::Map { .. } => format!("$.map_set({b}, {i}, {valor});"),
                    _ => format!("$.array_set({b}, {i}, {valor});"),
                }
            }
        }
    }

    // ---- expressões ----------------------------------------------------------

    /// O valor de `e` indo para um slot do tipo `ty`: copiado quando é um
    /// composto lido de um lugar.
    fn slot(&mut self, ty: &Type, e: &TypedExp) -> String {
        if let TypedExpKind::ModVar(nome) = &e.kind {
            return copia_se_preciso(ty, &format!("$e_{nome}"));
        }
        let v = self.exp(e);
        if tem_estado_mutavel(ty) && e_lugar(e) {
            format!("$.clonar({v})")
        } else {
            v
        }
    }

    fn exp(&mut self, e: &TypedExp) -> String {
        match &e.kind {
            TypedExpKind::Nil => "null".to_string(),
            TypedExpKind::Bool(b) => b.to_string(),
            TypedExpKind::Integer(n) => {
                if n.unsigned_abs() > MAXIMO_SEGURO as u64 {
                    self.erro(format!(
                        "o literal {n} passa de ±{MAXIMO_SEGURO}, o maior inteiro exato no \
                         JavaScript."
                    ));
                }
                n.to_string()
            }
            TypedExpKind::Float(x) => literal_float(*x),
            TypedExpKind::Decimal(texto) => {
                self.usa_decimal = true;
                let d = titan_runtime::Decimal::de_texto(texto)
                    .expect("o checker só deixa passar literal decimal válido");
                format!("new $d.Decimal({}n, {})", d.mantissa(), d.casas())
            }
            // T147: os dias e os milissegundos, já conferidos.
            TypedExpKind::Data(n) | TypedExpKind::DataHora(n) => n.to_string(),
            TypedExpKind::String(s) => texto_js(s),
            TypedExpKind::Var(nome) => self.nome(nome),
            TypedExpKind::ModVar(nome) if self.copia_estado && tem_estado_mutavel(&e.ty) => {
                format!("$.clonar($e_{nome})")
            }
            TypedExpKind::ModVar(nome) => format!("$e_{nome}"),
            // T158: o caminho conferido pelo driver, com os argumentos
            // codificados como segmento de URL.
            TypedExpKind::Rota { nome, args, caminho } => {
                use crate::checker::ParteDaRota;
                let partes = caminho
                    .get()
                    .unwrap_or_else(|| panic!("o caminho da rota '{nome}' não foi conferido pelo driver"));
                let ps: Vec<String> = partes
                    .iter()
                    .map(|p| match p {
                        ParteDaRota::Texto(t) => texto_js(t),
                        ParteDaRota::Arg(i) => format!("$.segmento({})", self.exp(&args[*i])),
                    })
                    .collect();
                if ps.len() == 1 { ps[0].clone() } else { format!("({})", ps.join(" + ")) }
            }
            // T184: as mensagens desta chave, uma função por idioma, no
            // próprio lugar: o navegador só recebe as que usa.
            TypedExpKind::Traducao { chave, valores, celula } => {
                use crate::traducoes::{Mensagem, Parte};
                let por_idioma = celula
                    .get()
                    .unwrap_or_else(|| panic!("a mensagem '{chave}' não foi conferida pelo driver"));
                let nome_de = |n: &str| {
                    let i = valores.iter().position(|(v, _)| v == n).expect("o driver conferiu os valores");
                    format!("v{i}")
                };
                let texto = |partes: &[Parte]| -> String {
                    let ps: Vec<String> = partes
                        .iter()
                        .map(|p| match p {
                            Parte::Texto(t) => texto_js(t),
                            Parte::Valor(n) => nome_de(n),
                        })
                        .collect();
                    match ps.as_slice() {
                        [] => "\"\"".to_string(),
                        [um] if matches!(partes[0], Parte::Texto(_)) => um.clone(),
                        // Um valor sozinho ainda precisa virar texto.
                        [um] => format!("`${{{um}}}`"),
                        // Dois números seguidos somariam.
                        _ if matches!(partes[0], Parte::Valor(_)) => format!("\"\" + {}", ps.join(" + ")),
                        _ => ps.join(" + "),
                    }
                };
                let parametros: Vec<String> = (0..valores.len()).map(|i| format!("v{i}")).collect();
                let funcoes: Vec<String> = por_idioma
                    .iter()
                    .map(|(idioma, m)| {
                        let corpo = match m {
                            Mensagem::Simples(p) => texto(p),
                            Mensagem::Plural { zero, um, outros } => {
                                let n = nome_de("n");
                                let zero =
                                    zero.as_ref().map(|z| format!("{n} === 0 ? {} : ", texto(z))).unwrap_or_default();
                                format!("{zero}{n} === 1 ? {} : {}", texto(um), texto(outros))
                            }
                        };
                        format!("{}: ({}) => {corpo}", texto_js(idioma), parametros.join(", "))
                    })
                    .collect();
                let plural = por_idioma[0].1.plural();
                let mut args = vec![format!("{{ {} }}", funcoes.join(", "))];
                for (nome, valor) in valores {
                    // O `n` do plural chega como número; os outros, em texto.
                    args.push(if (plural && nome == "n") || valor.ty == Type::String {
                        self.exp(valor)
                    } else {
                        self.exp(&TypedExp {
                            loc: valor.loc,
                            ty: Type::String,
                            kind: TypedExpKind::Concat(vec![valor.clone()]),
                        })
                    });
                }
                format!("$.traduz({})", args.join(", "))
            }
            // T163: no navegador só chega o formulário GET (a regra D1 recusa
            // a alteração no que o cliente alcança): os atributos calculados
            // e nada da sessão.
            TypedExpKind::Formulario { parte, campo, texto, args, celula } => {
                use crate::checker::ParteDoFormulario as P;
                let r = celula
                    .get()
                    .unwrap_or_else(|| panic!("o formulário do campo '{campo}' não foi conferido pelo driver"));
                match parte {
                    P::Abre if r.metodo == "GET" => texto_js(" method=\"get\">"),
                    P::Abre => texto_js(" method=\"post\">"),
                    P::Campo => texto_js(&r.atributos),
                    P::Valor => self.exp(&args[1]),
                    P::Reenvia => "false".to_string(),
                    P::Erro | P::Enviado => texto_js(""),
                    P::Marca => format!("({} ? {} : \"\")", self.exp(&args[2]), texto_js(&format!(" {texto}"))),
                }
            }
            TypedExpKind::Concat(partes) => {
                let ps: Vec<String> = partes
                    .iter()
                    .map(|p| {
                        let v = self.exp(p);
                        match &p.ty {
                            // T190: só o `{x}` de um template.
                            Type::Option { base } => {
                                let texto = self.em_texto(base, "v".to_string());
                                format!("$.titan_opcional({v}, (v) => {texto})")
                            }
                            ty => self.em_texto(ty, v),
                        }
                    })
                    .collect();
                format!("({})", ps.join(" + "))
            }
            TypedExpKind::Call { callee, args } => self.chamada(callee, args, &e.ty),
            TypedExpKind::Binop { op, lhs, rhs } => self.binop(*op, lhs, rhs, &e.ty),
            TypedExpKind::Unop { op, exp } => self.unop(*op, exp),
            TypedExpKind::Index { base, index } => {
                let b = self.exp(base);
                let i = self.exp(index);
                match &base.ty {
                    Type::Map { .. } => format!("$.map_get({b}, {i})"),
                    _ => format!("$.array_get({b}, {i})"),
                }
            }
            TypedExpKind::Field { base, name } => {
                format!("{}.{}", self.exp(base), campo_js(name))
            }
            // T148: a relação que a consulta não trouxe é `undefined`.
            TypedExpKind::LeRelacao { exp, modelo, campo } => format!(
                "$.carregada({}, {}, {})",
                self.exp(exp),
                texto_js(modelo),
                texto_js(campo)
            ),
            TypedExpKind::RelacaoVazia => "undefined".to_string(),
            // O banco (T150) é do servidor: um erro por módulo basta.
            TypedExpKind::ConsultaDe { .. }
            | TypedExpKind::PassoDeConsulta { .. }
            | TypedExpKind::FimDeConsulta { .. }
            | TypedExpKind::Tarefa { .. }
            | TypedExpKind::MetodoDeRegistro { .. } => {
                if self.capabilities_recusadas.insert(format!("{}:banco", self.modulo_atual)) {
                    self.erro(
                        "as consultas, o Active Record de um modelo e a `tarefa(...)` vão ao banco, que é do \
                         servidor e só existe no alvo Rust; no cliente, peça os dados ao servidor.",
                    );
                }
                "undefined".to_string()
            }
            TypedExpKind::ArrayLit(itens) => {
                let vs: Vec<String> = itens.iter().map(|i| self.slot(&i.ty, i)).collect();
                format!("[{}]", vs.join(", "))
            }
            TypedExpKind::RecordLit { type_name, fields } => {
                let vs: Vec<String> = fields
                    .iter()
                    .map(|(campo, v)| format!("{}: {}", campo_js(campo), self.slot(&v.ty, v)))
                    .collect();
                self.classes_usadas.insert(type_name.clone());
                format!("new {type_name}({{{}}})", vs.join(", "))
            }
            TypedExpKind::MapLit(pares) => {
                let vs: Vec<String> = pares
                    .iter()
                    .map(|(k, v)| format!("[{}, {}]", self.exp(k), self.slot(&v.ty, v)))
                    .collect();
                format!("$.mapa([{}])", vs.join(", "))
            }
            TypedExpKind::Adjust(inner) => format!("{}[0]", self.exp(inner)),
            TypedExpKind::Extra { exp, index } => format!("{}[{index}]", self.exp(exp)),
            TypedExpKind::SomeOf(inner) => self.slot(&inner.ty, inner),
            TypedExpKind::Cast { kind, exp } => match kind {
                CastKind::IntToFloat => self.exp(exp),
                CastKind::FloatToInt => format!("$.float_para_inteiro({})", self.exp(exp)),
                CastKind::IntToDecimal => {
                    self.usa_decimal = true;
                    format!("$d.dec_de_inteiro({})", self.exp(exp))
                }
                CastKind::DecimalToFloat => {
                    self.usa_decimal = true;
                    format!("$d.dec_para_float({})", self.exp(exp))
                }
                CastKind::ToValue => {
                    let v = self.exp(exp);
                    self.para_valor(&exp.ty, &v)
                }
                CastKind::FromValue => {
                    let f = match &e.ty {
                        Type::Boolean => "value_to_boolean",
                        Type::Integer => "value_to_integer",
                        Type::Float => "value_to_float",
                        _ => "value_to_string",
                    };
                    format!("$.{f}({})", self.exp(exp))
                }
            },
            TypedExpKind::VariantLit {
                enum_name,
                variant,
                args,
            } => {
                let vs: Vec<String> = args.iter().map(|a| self.slot(&a.ty, a)).collect();
                self.classes_usadas.insert(enum_name.clone());
                format!("new {enum_name}({}, [{}])", texto_js(variant), vs.join(", "))
            }
            // `match` como expressão: uma função-seta chamada na hora (com
            // `await` quando a função atual é assíncrona, porque um braço pode
            // esperar).
            TypedExpKind::Match { exp, arms } => {
                let escrutinado = self.exp(exp);
                let m = self.temporario();
                let mut corpo = String::new();
                self.abre();
                let mut primeiro = true;
                for arm in arms {
                    let teste = match &arm.pattern {
                        TypedPattern::Variant { name, .. } => {
                            Some(format!("{m}.variante === {}", texto_js(name)))
                        }
                        TypedPattern::Wildcard { .. } => None,
                    };
                    let abertura = match (&teste, primeiro) {
                        (Some(t), true) => format!("if ({t}) {{"),
                        (Some(t), false) => format!("}} else if ({t}) {{"),
                        (None, true) => "{".to_string(),
                        (None, false) => "} else {".to_string(),
                    };
                    Self::linha(&mut corpo, 1, &abertura);
                    primeiro = false;
                    self.abre();
                    self.ligacoes(&mut corpo, &arm.pattern, &m, 2);
                    let v = self.slot(&arm.body.ty, &arm.body);
                    Self::linha(&mut corpo, 2, &format!("return {v};"));
                    self.fecha();
                }
                self.fecha();
                if !primeiro {
                    Self::linha(&mut corpo, 1, "}");
                }
                let corpo = corpo
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                if self.assincrona {
                    format!("(await (async ({m}) => {{ {corpo} }})({escrutinado}))")
                } else {
                    format!("(({m}) => {{ {corpo} }})({escrutinado})")
                }
            }
        }
    }

    /// Uma condição de `if`/`while`: os parênteses do comando já delimitam.
    fn condicao(&mut self, e: &TypedExp) -> String {
        sem_parenteses(self.exp(e))
    }

    /// O texto que o `..` põe de um valor `v` do tipo `ty`.
    fn em_texto(&mut self, ty: &Type, v: String) -> String {
        match ty {
            Type::Integer => format!("$.inteiro_para_texto({v})"),
            Type::Float => format!("$.float_para_texto({v})"),
            Type::Decimal => format!("String({v})"),
            Type::Data => {
                self.usa_datas = true;
                format!("$h.data_texto({v})")
            }
            Type::DataHora => {
                self.usa_datas = true;
                format!("$h.data_hora_texto({v})")
            }
            _ => v,
        }
    }

    fn binop(&mut self, op: BinOp, lhs: &TypedExp, rhs: &TypedExp, ty: &Type) -> String {
        if lhs.ty == Type::Decimal || rhs.ty == Type::Decimal {
            return self.binop_decimal(op, lhs, rhs);
        }
        let inteiro = *ty == Type::Integer;
        let (a, b) = (self.exp(lhs), self.exp(rhs));
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul => {
                let s = match op {
                    BinOp::Add => "+",
                    BinOp::Sub => "-",
                    _ => "*",
                };
                if inteiro {
                    format!("$.inteiro({a} {s} {b})")
                } else {
                    format!("({a} {s} {b})")
                }
            }
            BinOp::Div if inteiro => format!("$.div_inteiro({a}, {b})"),
            BinOp::Div => format!("({a} / {b})"),
            BinOp::Mod if inteiro => format!("$.resto_inteiro({a}, {b})"),
            BinOp::Mod => format!("({a} % {b})"),
            BinOp::IDiv if inteiro => format!("$.idiv({a}, {b})"),
            BinOp::IDiv => format!("$.piso({a} / {b})"),
            BinOp::Pow => format!("({a} ** {b})"),
            BinOp::Shl => format!("$.shl({a}, {b})"),
            BinOp::Shr => format!("$.shr({a}, {b})"),
            BinOp::BAnd => format!("$.band({a}, {b})"),
            BinOp::BOr => format!("$.bor({a}, {b})"),
            BinOp::BXor => format!("$.bxor({a}, {b})"),
            BinOp::And => format!("({a} && {b})"),
            BinOp::Or => format!("({a} || {b})"),
            BinOp::Eq | BinOp::Ne => {
                let negado = op == BinOp::Ne;
                let comparacao = if compara_por_identidade(&lhs.ty) && compara_por_identidade(&rhs.ty) {
                    format!("{a} {} {b}", if negado { "!==" } else { "===" })
                } else {
                    format!("{}$.igual({a}, {b})", if negado { "!" } else { "" })
                };
                format!("({comparacao})")
            }
            BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => {
                let s = match op {
                    BinOp::Lt => "<",
                    BinOp::Gt => ">",
                    BinOp::Le => "<=",
                    _ => ">=",
                };
                if lhs.ty == Type::String {
                    format!("($.compara_texto({a}, {b}) {s} 0)")
                } else {
                    format!("({a} {s} {b})")
                }
            }
        }
    }

    /// Uma conta ou comparação com `decimal` (T146), no `decimal.js`; o
    /// integer do outro lado é promovido.
    fn binop_decimal(&mut self, op: BinOp, lhs: &TypedExp, rhs: &TypedExp) -> String {
        self.usa_decimal = true;
        let lado = |g: &mut Self, e: &TypedExp| {
            let v = g.exp(e);
            if e.ty == Type::Integer {
                format!("$d.dec_de_inteiro({v})")
            } else {
                v
            }
        };
        let (a, b) = (lado(self, lhs), lado(self, rhs));
        match op {
            BinOp::Add => format!("$d.dec_soma({a}, {b})"),
            BinOp::Sub => format!("$d.dec_subtrai({a}, {b})"),
            BinOp::Mul => format!("$d.dec_multiplica({a}, {b})"),
            BinOp::Eq => format!("$d.dec_igual({a}, {b})"),
            BinOp::Ne => format!("(!$d.dec_igual({a}, {b}))"),
            BinOp::Lt => format!("($d.dec_compara({a}, {b}) < 0)"),
            BinOp::Gt => format!("($d.dec_compara({a}, {b}) > 0)"),
            BinOp::Le => format!("($d.dec_compara({a}, {b}) <= 0)"),
            BinOp::Ge => format!("($d.dec_compara({a}, {b}) >= 0)"),
            outro => unreachable!("o checker não deixa `{outro:?}` com decimal"),
        }
    }

    fn unop(&mut self, op: UnOp, operand: &TypedExp) -> String {
        let v = self.exp(operand);
        match op {
            UnOp::Neg if operand.ty == Type::Decimal => {
                self.usa_decimal = true;
                format!("$d.dec_negativo({v})")
            }
            UnOp::Neg if operand.ty == Type::Integer => format!("$.inteiro(-{v})"),
            UnOp::Neg => format!("(-{v})"),
            UnOp::Not => format!("(!{v})"),
            UnOp::BNot => format!("$.bnot({v})"),
            UnOp::Len => match &operand.ty {
                Type::String => format!("$.string_len({v})"),
                Type::Map { .. } => format!("$.map_len({v})"),
                _ => format!("$.array_len({v})"),
            },
        }
    }

    /// Uma chamada, com `await` quando quem é chamado é assíncrono. `ty` é o
    /// tipo do resultado (o destino de `json.decodifica`).
    fn chamada(&mut self, callee: &Callee, args: &[TypedExp], ty: &Type) -> String {
        let argumentos = |g: &mut Self, extra: Option<&TypedExp>| -> String {
            let mut vs: Vec<String> = Vec::new();
            if let Some(recv) = extra {
                vs.push(g.exp(recv));
            }
            vs.extend(args.iter().map(|a| g.exp(a)));
            vs.join(", ")
        };
        let (texto, efeitos) = match callee {
            Callee::Direct(nome) if crate::builtins::lookup(nome).is_some() => {
                (format!("$.{nome}({})", argumentos(self, None)), Efeitos::NENHUM)
            }
            Callee::Direct(nome) => (
                format!("titan_{nome}({})", argumentos(self, None)),
                self.efeitos_funcs
                    .get(&(self.modulo_atual.clone(), nome.clone()))
                    .copied()
                    .unwrap_or(Efeitos::NENHUM),
            ),
            Callee::RecordMethod { recv, record, name } => {
                self.classes_usadas.insert(record.clone());
                (
                    format!("{record}.titan_{name}({})", argumentos(self, Some(recv))),
                    self.efeitos_metodos
                        .get(&(record.clone(), name.clone()))
                        .copied()
                        .unwrap_or(Efeitos::NENHUM),
                )
            }
            Callee::Static { record, name } => {
                self.classes_usadas.insert(record.clone());
                (
                    format!("{record}.titan_{name}({})", argumentos(self, None)),
                    self.efeitos_metodos
                        .get(&(record.clone(), name.clone()))
                        .copied()
                        .unwrap_or(Efeitos::NENHUM),
                )
            }
            Callee::Foreign(nome) => {
                self.erro(format!(
                    "`foreign function {nome}` chama código C, que não existe no navegador."
                ));
                (String::from("undefined"), Efeitos::NENHUM)
            }
            Callee::Module { module, name } => {
                match crate::capabilities::lookup_module(module) {
                    Some(capability) => {
                        if !self.confere_capability(module) {
                            return String::from("undefined");
                        }
                        // `decimal` (T146): as funções estão no mesmo
                        // `decimal.js` dos operadores, já importado como `$d`.
                        if module == "decimal" {
                            self.usa_decimal = true;
                            return format!("$d.{name}({})", argumentos(self, None));
                        }
                        if module == "idioma" {
                            if name == "atual" {
                                return "$.idioma()".to_string();
                            }
                            self.erro(format!(
                                "`idioma.{name}` é do servidor, que escolhe o idioma da requisição e o guarda na \
                                 sessão: no navegador só existe o `idioma.atual()`. Para trocar, envie um \
                                 formulário a uma rota que chama `idioma.troca`."
                            ));
                            return String::from("undefined");
                        }
                        self.capabilities_usadas.insert(module.clone());
                        if module == "json" {
                            self.json_le |= name != "codifica";
                            let alvo = if name == "codifica" {
                                args.first().map(|a| a.ty.clone()).unwrap_or(Type::Invalid)
                            } else {
                                ty.clone()
                            };
                            let tipo = self.tipo_json(&alvo);
                            (
                                format!("$c_json.{name}({tipo}, {})", argumentos(self, None)),
                                Efeitos::NENHUM,
                            )
                        } else {
                            let efeitos = capability
                                .find_function(name)
                                .map_or(Efeitos::NENHUM, |f| f.efeitos);
                            (
                                format!("$c_{module}.{name}({})", argumentos(self, None)),
                                efeitos,
                            )
                        }
                    }
                    // Módulo de usuário (T81/T82).
                    None => {
                        self.modulos_usados.insert(module.clone());
                        (
                            format!("$m_{module}.titan_{name}({})", argumentos(self, None)),
                            self.efeitos_funcs
                                .get(&(module.clone(), name.clone()))
                                .copied()
                                .unwrap_or(Efeitos::NENHUM),
                        )
                    }
                }
            }
            // Método sobre tipo opaco: só o `DataFrame` do `data` tem.
            Callee::Method { module, .. } => {
                self.confere_capability(module);
                (String::from("undefined"), Efeitos::NENHUM)
            }
        };
        if efeitos.assincrono {
            format!("(await {texto})")
        } else {
            texto
        }
    }

    /// A descrição de um tipo para o `json.js`: texto para as primitivas,
    /// array para os compostos, e uma função que devolve a classe para
    /// records e enums (a classe pode ser declarada depois, ou ser recursiva).
    fn tipo_json(&mut self, ty: &Type) -> String {
        match ty {
            Type::Nil => "\"nil\"".to_string(),
            Type::Boolean => "\"boolean\"".to_string(),
            Type::Integer => "\"integer\"".to_string(),
            Type::Float => "\"float\"".to_string(),
            // T146: o leitor vai no descritor; o `json.js` e o `props.js`
            // não importam o `decimal.js`.
            Type::Decimal => {
                self.usa_decimal = true;
                "[\"decimal\", $d.dec_le]".to_string()
            }
            // T147: o leitor e o escritor vão no descritor, como no decimal.
            Type::Data => {
                self.usa_datas = true;
                "[\"data\", $h.data_le, $h.data_texto]".to_string()
            }
            Type::DataHora => {
                self.usa_datas = true;
                "[\"data_hora\", $h.data_hora_le, $h.data_hora_texto]".to_string()
            }
            Type::String => "\"string\"".to_string(),
            Type::Array { elem } => format!("[\"array\", {}]", self.tipo_json(elem)),
            Type::Option { base } => format!("[\"opcional\", {}]", self.tipo_json(base)),
            Type::Relacao { base } => format!("[\"relacao\", {}]", self.tipo_json(base)),
            Type::Map { keys, values } => format!(
                "[\"map\", {}, {}]",
                self.tipo_json(keys),
                self.tipo_json(values)
            ),
            Type::Record { name, .. } => {
                self.classes_usadas.insert(name.clone());
                format!("[\"record\", () => {name}]")
            }
            Type::Sum { name, .. } => {
                self.classes_usadas.insert(name.clone());
                format!("[\"enum\", () => {name}]")
            }
            // T175: o record de um formulário com arquivo. Não vem de JSON;
            // o `formulario.js` o monta do `<input type="file">`.
            t if crate::regras::e_arquivo(t) => "\"arquivo\"".to_string(),
            outro => {
                self.erro(format!(
                    "o tipo {} não tem forma JSON.",
                    crate::checker::type_name(outro)
                ));
                "null".to_string()
            }
        }
    }

    /// `x as value` (T70): o `$.Valor` com o tipo de origem, recursivamente.
    /// `v` é uma expressão já avaliada uma vez (os compostos a reusam dentro
    /// de uma função-seta).
    fn para_valor(&mut self, ty: &Type, v: &str) -> String {
        match ty {
            Type::Nil => "$.valor_nil()".to_string(),
            Type::Boolean => format!("$.valor_boolean({v})"),
            Type::Integer => format!("$.valor_integer({v})"),
            Type::Float => format!("$.valor_float({v})"),
            Type::String => format!("$.valor_string({v})"),
            Type::Value => v.to_string(),
            Type::Array { elem } => {
                let e = self.temporario();
                let dentro = self.para_valor(elem, &e);
                format!("$.valor_array({v}.map(({e}) => {dentro}))")
            }
            Type::Map { keys, values } => {
                let (k, x) = (self.temporario(), self.temporario());
                let ck = self.para_valor(keys, &k);
                let cx = self.para_valor(values, &x);
                format!("$.valor_map([...{v}].map(([{k}, {x}]) => [{ck}, {cx}]))")
            }
            Type::Record { name, fields } => {
                let campos = self
                    .records
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| fields.clone());
                let r = self.temporario();
                let partes: Vec<String> = campos
                    .iter()
                    .map(|(campo, cty)| {
                        let acesso = format!("{r}.{}", campo_js(campo));
                        format!("[{}, {}]", texto_js(campo), self.para_valor(cty, &acesso))
                    })
                    .collect();
                format!(
                    "(({r}) => $.valor_record({}, [{}]))({v})",
                    texto_js(name),
                    partes.join(", ")
                )
            }
            Type::Option { base } => {
                let o = self.temporario();
                let dentro = self.para_valor(base, &o);
                format!("(({o}) => {o} === null ? $.valor_nil() : $.valor_opcional({dentro}))({v})")
            }
            outro => {
                self.erro(format!(
                    "o tipo {} não sobe para `value` no alvo JS.",
                    crate::checker::type_name(outro)
                ));
                v.to_string()
            }
        }
    }

    // ---- validar() (T118) ------------------------------------------------------

    fn validar(&mut self, out: &mut String, fields: &[(String, Type)], regras: &[Vec<Regra>]) {
        let d = 2;
        // T198: o record que cabe num formulário também confere só os campos
        // lidos (`lidos`), quando outro não se leu (veja o `formulario.js`).
        let de_formulario = self.usa_json
            && fields.iter().all(|(_, ty)| {
                let mut nomes = Vec::new();
                crate::regras::records_alcancados(ty, &mut nomes);
                nomes.is_empty()
            });
        Self::linha(out, 1, if de_formulario { "static titan_validar(self, lidos = self) {" } else { "static titan_validar(self) {" });
        Self::linha(out, d, "const erros = $.mapa([]);");
        self.contador = 0;
        for ((campo, ty), rs) in fields.iter().zip(regras) {
            let valor = format!("self.{}", campo_js(campo));
            if de_formulario && crate::regras::valida_algo(rs) {
                Self::linha(out, d, &format!("if ({} in lidos) {{", texto_js(&campo_js(campo))));
                self.validacao(out, d + 1, &valor, ty, rs, &texto_js(campo));
                Self::linha(out, d, "}");
            } else {
                self.validacao(out, d, &valor, ty, rs, &texto_js(campo));
            }
        }
        Self::linha(out, d, "return erros;");
        Self::linha(out, 1, "}");
    }

    fn alcanca_validavel(&self, ty: &Type) -> bool {
        let mut nomes = Vec::new();
        crate::regras::records_alcancados(ty, &mut nomes);
        nomes.iter().any(|n| self.validaveis.contains(n))
    }

    /// O espelho de `emit_validacao_valor` do backend Rust.
    fn validacao(
        &mut self,
        out: &mut String,
        depth: usize,
        valor: &str,
        ty: &Type,
        regras: &[Regra],
        caminho: &str,
    ) {
        let tem_regra = crate::regras::valida_algo(regras);
        let aninhado = self.alcanca_validavel(ty);
        if !tem_regra && !aninhado {
            return;
        }
        if let Type::Option { base } = ty {
            let o = self.temporario();
            Self::linha(out, depth, &format!("const {o} = {valor};"));
            Self::linha(out, depth, &format!("if ({o} !== null) {{"));
            self.validacao(out, depth + 1, &o, base, regras, caminho);
            Self::linha(out, depth, "}");
            return;
        }
        for regra in regras {
            let linha = match (regra, ty) {
                (Regra::Tamanho { min, max, .. }, Type::String) => {
                    format!("$v.tamanho_texto(erros, {caminho}, {valor}, {min}, {max});")
                }
                (Regra::Tamanho { min, max, .. }, Type::Array { .. }) => format!(
                    "$v.tamanho_itens(erros, {caminho}, {valor}.length, {min}, {max}, \"item\", \"itens\");"
                ),
                (Regra::Tamanho { min, max, .. }, Type::Map { .. }) => format!(
                    "$v.tamanho_itens(erros, {caminho}, {valor}.size, {min}, {max}, \"entrada\", \"entradas\");"
                ),
                (Regra::Minimo { valor: m, .. }, Type::Integer) => {
                    format!("$v.minimo_inteiro(erros, {caminho}, {valor}, {});", literal_js(m))
                }
                (Regra::Minimo { valor: m, .. }, Type::Float) => {
                    format!("$v.minimo_float(erros, {caminho}, {valor}, {});", literal_js(m))
                }
                (Regra::Maximo { valor: m, .. }, Type::Integer) => {
                    format!("$v.maximo_inteiro(erros, {caminho}, {valor}, {});", literal_js(m))
                }
                (Regra::Maximo { valor: m, .. }, Type::Float) => {
                    format!("$v.maximo_float(erros, {caminho}, {valor}, {});", literal_js(m))
                }
                (Regra::Minimo { valor: m, .. } | Regra::Maximo { valor: m, .. }, Type::Decimal) => {
                    self.usa_decimal = true;
                    let d = crate::regras::literal_como_decimal(m)
                        .expect("o limite decimal já foi conferido");
                    let funcao = if matches!(regra, Regra::Minimo { .. }) {
                        "minimo_decimal"
                    } else {
                        "maximo_decimal"
                    };
                    format!(
                        "$v.{funcao}(erros, {caminho}, {valor}, new $d.Decimal({}n, {}));",
                        d.mantissa(),
                        d.casas()
                    )
                }
                (Regra::Formato { formato, .. }, Type::String) => match formato {
                    Formato::Email => format!("$v.email(erros, {caminho}, {valor});"),
                    Formato::Url => format!("$v.url(erros, {caminho}, {valor});"),
                    Formato::Regex(p) => {
                        format!("$v.formato(erros, {caminho}, {valor}, {});", texto_js(p))
                    }
                },
                (Regra::UmDe { valores, .. }, Type::String | Type::Integer) => {
                    let opcoes: Vec<String> = valores.iter().map(literal_js).collect();
                    let f = if *ty == Type::String {
                        "um_de_texto"
                    } else {
                        "um_de_inteiro"
                    };
                    format!("$v.{f}(erros, {caminho}, {valor}, [{}]);", opcoes.join(", "))
                }
                // T175: o tamanho e o tipo pelos bytes, que o `formulario.js`
                // leu do arquivo escolhido.
                (Regra::TamanhoMaximo { escrito, .. }, _) => format!(
                    "$v.tamanho_maximo(erros, {caminho}, {}, {}, {});",
                    lista_de_arquivos(valor, ty),
                    crate::regras::bytes_do_tamanho(escrito).expect("o tamanho já foi conferido"),
                    texto_js(escrito)
                ),
                (Regra::Tipos { tipos, .. }, _) => {
                    let aceitos: Vec<String> = tipos.iter().map(|t| texto_js(t)).collect();
                    format!(
                        "$v.tipos(erros, {caminho}, {}, [{}], {});",
                        lista_de_arquivos(valor, ty),
                        aceitos.join(", "),
                        texto_js(&crate::regras::lista_de_tipos(tipos))
                    )
                }
                _ => continue,
            };
            Self::linha(out, depth, &linha);
        }
        if !aninhado {
            return;
        }
        match ty {
            Type::Record { name, .. } => {
                self.classes_usadas.insert(name.clone());
                Self::linha(
                    out,
                    depth,
                    &format!("$v.aninhado(erros, {caminho}, {name}.titan_validar({valor}));"),
                );
            }
            Type::Array { elem } => {
                let (i, c) = (self.temporario(), self.temporario());
                Self::linha(
                    out,
                    depth,
                    &format!("for (let {i} = 0; {i} < {valor}.length; {i}++) {{"),
                );
                Self::linha(
                    out,
                    depth + 1,
                    &format!("const {c} = {caminho} + \"[\" + ({i} + 1) + \"]\";"),
                );
                self.validacao(out, depth + 1, &format!("{valor}[{i}]"), elem, &[], &c);
                Self::linha(out, depth, "}");
            }
            Type::Map { values, .. } => {
                let (k, x, c) = (self.temporario(), self.temporario(), self.temporario());
                Self::linha(out, depth, &format!("for (const [{k}, {x}] of {valor}) {{"));
                Self::linha(out, depth + 1, &format!("const {c} = {caminho} + \".\" + {k};"));
                self.validacao(out, depth + 1, &x, values, &[], &c);
                Self::linha(out, depth, "}");
            }
            _ => {}
        }
    }
}

/// Tira um par de parênteses que envolve a expressão inteira.
/// Os arquivos de um campo (T175) como array.
fn lista_de_arquivos(valor: &str, ty: &Type) -> String {
    match ty {
        Type::Array { .. } => valor.to_string(),
        _ => format!("[{valor}]"),
    }
}

fn sem_parenteses(s: String) -> String {
    let b = s.as_bytes();
    if b.first() != Some(&b'(') || b.last() != Some(&b')') {
        return s;
    }
    // O primeiro `(` precisa fechar no último caractere, e não antes
    // (`(a) && (b)`). Strings literais podem ter parênteses: são puladas.
    let mut nivel = 0i32;
    let mut em_texto = false;
    let mut escape = false;
    for (i, &c) in b.iter().enumerate() {
        if em_texto {
            match (escape, c) {
                (true, _) => escape = false,
                (false, b'\\') => escape = true,
                (false, b'"') => em_texto = false,
                _ => {}
            }
            continue;
        }
        match c {
            b'"' => em_texto = true,
            b'(' => nivel += 1,
            b')' => {
                nivel -= 1;
                if nivel == 0 && i != b.len() - 1 {
                    return s;
                }
            }
            _ => {}
        }
    }
    s[1..s.len() - 1].to_string()
}

/// Tem estado que o Titan muta por dentro (`v[i] = x`, `p.campo = x`) e por
/// isso copia ao mudar de slot. `enum` e `value` não entram: são imutáveis por
/// dentro no Titan.
fn tem_estado_mutavel(ty: &Type) -> bool {
    match ty {
        Type::Array { .. } | Type::Map { .. } | Type::Record { .. } => true,
        Type::Option { base } => tem_estado_mutavel(base),
        _ => false,
    }
}

/// A regra de `precisa_clone` do backend Rust: o valor sai de um lugar que
/// outra variável ainda enxerga.
fn e_lugar(e: &TypedExp) -> bool {
    matches!(
        &e.kind,
        TypedExpKind::Var(_)
            | TypedExpKind::ModVar(_)
            | TypedExpKind::Index { .. }
            | TypedExpKind::Field { .. }
    )
}

/// `true` se a expressão é uma variável de módulo, ou um campo ou índice
/// dela (T126).
fn raiz_e_modvar(e: &TypedExp) -> bool {
    match &e.kind {
        TypedExpKind::ModVar(_) => true,
        TypedExpKind::Index { base, .. } | TypedExpKind::Field { base, .. } => raiz_e_modvar(base),
        _ => false,
    }
}

fn copia_se_preciso(ty: &Type, v: &str) -> String {
    if tem_estado_mutavel(ty) {
        format!("$.clonar({v})")
    } else {
        v.to_string()
    }
}

/// `==` com `===`: escalares, `string`, `nil` e opcionais deles. O resto
/// (compostos, `enum`, `value`) compara por estrutura.
fn compara_por_identidade(ty: &Type) -> bool {
    match ty {
        Type::Nil
        | Type::Boolean
        | Type::Integer
        | Type::Float
        | Type::Data
        | Type::DataHora
        | Type::String => true,
        Type::Option { base } => compara_por_identidade(base),
        _ => false,
    }
}

/// Nome de campo como propriedade JS. `__proto__` trocaria o protótipo do
/// objeto em vez de criar o campo.
fn campo_js(nome: &str) -> String {
    if nome == "__proto__" {
        "__proto__$".to_string()
    } else {
        nome.to_string()
    }
}

/// Um float literal: o `{:?}` do Rust volta exatamente ao mesmo valor e é
/// sintaxe válida de número no JavaScript.
fn literal_float(x: f64) -> String {
    format!("{x:?}")
}

fn literal_js(valor: &Literal) -> String {
    match valor {
        Literal::Nil => "null".to_string(),
        Literal::Boolean(b) => b.to_string(),
        Literal::Integer(n) => n.to_string(),
        Literal::Float(x) => literal_float(*x),
        Literal::String(s) => texto_js(s),
    }
}

/// Um texto como literal de string do JavaScript.
pub(crate) fn texto_js(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' || c == '\u{7f}' => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests;

pub mod fatia;
