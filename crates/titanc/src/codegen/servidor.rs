//! O servidor gerado de um programa com `rotas` (Titan Web, T130).
//!
//! Emite o `mod titan_servidor` — um handler axum por rota e o
//! `Router` — e o `fn main` que, em vez de chamar a `main` do Titan, sobe o
//! servidor (`./app`) ou imprime a tabela de rotas (`./app rotas`).
//!
//! Cada handler faz, em ordem:
//!
//! 1. os middlewares da rota, cada um com a `web.Requisicao`: o primeiro que
//!    devolve uma resposta encerra a requisição;
//! 2. os parâmetros do controlador, cada um da sua origem — o caminho (404
//!    se não converte), o corpo (400), a query (422, com todos os campos de
//!    uma vez) — e a validação do record (422);
//! 3. a chamada do controlador, protegida (um erro de execução vira 500) e,
//!    se ele usa o estado, sob o lock que o devolve ao de antes em caso de
//!    erro. Se ele escreve no banco (T152), numa transação, dentro do lock:
//!    confirmada no sucesso, desfeita no erro junto com o estado;
//! 4. a conversão do retorno em resposta.
//!
//! O programa que usa o banco o abre ao subir (T152): sem
//! `TITAN_BANCO_URL`, ou com uma errada, o servidor não sobe.

use std::collections::HashMap;

use super::*;
use crate::ast::{Metodo, QuandoRoda, Regra, TipoDeRotas};
use crate::checker::{
    Alvo, ArgDeMiddleware, Origem, PaginaDeErro, ProvedorDeUsuario, RetornoDeRota, RotaChecada, TarefaChecada,
    UsoDoUsuario,
};

/// O nome do `mod` do servidor no Rust gerado.
const MOD: &str = "titan_servidor";

/// O que o servidor precisa saber de um record: os campos e as regras.
pub(super) struct RecordInfo {
    pub fields: Vec<(String, Type)>,
    pub regras: Vec<Vec<Regra>>,
    pub validavel: bool,
    /// Os campos `privado` de um modelo (T148), que não vão ao JSON.
    pub privados: HashSet<String>,
}

/// Os records de todos os módulos, pelo nome.
pub(super) fn records_de(programas: &[&TypedProgram]) -> HashMap<String, RecordInfo> {
    let mut records = HashMap::new();
    for programa in programas {
        for top in programa.iter() {
            if let TypedTopLevel::Record {
                name,
                fields,
                regras,
                validavel,
                ..
            } = top
            {
                records.entry(name.clone()).or_insert_with(|| RecordInfo {
                    fields: fields.clone(),
                    regras: regras.clone(),
                    validavel: *validavel,
                    privados: HashSet::new(),
                });
            }
        }
    }
    for programa in programas {
        for top in programa.iter() {
            if let TypedTopLevel::Modelo { meta, .. } = top
                && let Some(info) = records.get_mut(&meta.nome)
            {
                info.privados = meta.colunas.iter().filter(|c| c.privado).map(|c| c.campo.clone()).collect();
            }
        }
    }
    records
}

/// Os enums de todos os módulos, pelo nome, com as variantes.
pub(super) fn enums_de(programas: &[&TypedProgram]) -> HashMap<String, Vec<(String, Vec<Type>)>> {
    let mut enums = HashMap::new();
    for programa in programas {
        for top in programa.iter() {
            if let TypedTopLevel::Enum { name, variants, .. } = top {
                enums.entry(name.clone()).or_insert_with(|| variants.clone());
            }
        }
    }
    enums
}

/// Os prefixos dos blocos de `rotas api` (T166).
pub fn prefixos_api_de(program: &TypedProgram) -> &[String] {
    program
        .iter()
        .find_map(|top| match top {
            TypedTopLevel::Rotas { prefixos_api, .. } => Some(prefixos_api.as_slice()),
            _ => None,
        })
        .unwrap_or_default()
}

/// A página de erro do programa (T166), se declarada.
pub fn pagina_de_erro_de(program: &TypedProgram) -> Option<&PaginaDeErro> {
    program.iter().find_map(|top| match top {
        TypedTopLevel::Rotas { pagina_de_erro, .. } => pagina_de_erro.as_ref(),
        _ => None,
    })
}

/// `usuario -> f` (T172), se o programa o declara.
pub fn usuario_de(program: &TypedProgram) -> Option<&ProvedorDeUsuario> {
    program.iter().find_map(|top| match top {
        TypedTopLevel::Rotas { usuario, .. } => usuario.as_ref(),
        _ => None,
    })
}

/// As rotas do programa, se ele as tem (só o principal pode ter).
pub fn rotas_de(program: &TypedProgram) -> Option<&[RotaChecada]> {
    program.iter().find_map(|top| match top {
        TypedTopLevel::Rotas { rotas, .. } => Some(rotas.as_slice()),
        _ => None,
    })
}

/// As tarefas do programa (T178), se ele as declara.
pub fn tarefas_de(program: &TypedProgram) -> &[TarefaChecada] {
    program
        .iter()
        .find_map(|top| match top {
            TypedTopLevel::Tarefas { tarefas, .. } => Some(tarefas.as_slice()),
            _ => None,
        })
        .unwrap_or_default()
}

/// A tabela de rotas como `./app rotas` e `titan rotas` (T132) a
/// imprimem: método, caminho, controlador e os middlewares.
pub fn tabela_de_rotas(rotas: &[RotaChecada]) -> String {
    let largura = rotas.iter().map(|r| r.caminho.chars().count()).max().unwrap_or(0);
    let mut texto = String::new();
    for rota in rotas {
        // T158: o nome da rota, que `rota(nome, ...)` usa; o controlador só
        // aparece quando difere (um `import ... as`).
        let alvo = rota.controlador.to_string();
        let quem = if alvo == rota.nome { alvo } else { format!("{} ({alvo})", rota.nome) };
        let mut linha = format!("{:<7} {:<largura$}  {quem}", rota.metodo.http(), rota.caminho);
        if !rota.middlewares.is_empty() {
            let nomes: Vec<String> = rota.middlewares.iter().map(|m| m.alvo.to_string()).collect();
            linha.push_str(&format!("  (com {})", nomes.join(", ")));
        }
        // T152: quem escreve no banco, e o `get` que tem licença para isso.
        if rota.permite_escrita {
            linha.push_str("  [escreve: permite escrita]");
        } else if rota.escreve {
            linha.push_str("  [escreve]");
        }
        texto.push_str(linha.trim_end());
        texto.push('\n');
    }
    texto
}

/// O contexto da emissão do servidor.
pub(super) struct Servidor<'a> {
    pub rotas: &'a [RotaChecada],
    /// O módulo principal no multi-módulo; `None` no arquivo único.
    pub principal: Option<&'a str>,
    /// O nome do programa, título do documento OpenAPI.
    pub titulo: &'a str,
    pub qual: &'a Qualificacao,
    pub efeitos: &'a TabelaDeEfeitos,
    pub estado: bool,
    pub records: &'a HashMap<String, RecordInfo>,
    pub enums: &'a HashMap<String, Vec<(String, Vec<Type>)>>,
    /// O que o `[web]` do manifesto diz: as sementes e o limite de envio.
    pub opcoes: OpcoesDoServidor<'a>,
    /// `erro -> f` (T166).
    pub pagina_de_erro: Option<&'a PaginaDeErro>,
    /// Os prefixos das `rotas api` (T166).
    pub prefixos_api: &'a [String],
    /// `usuario -> f` (T172).
    pub usuario: Option<&'a ProvedorDeUsuario>,
    /// O bloco `tarefas` (T178).
    pub tarefas: &'a [TarefaChecada],
    /// O programa chama `web.url` (T181).
    pub usa_url: bool,
}

impl Servidor<'_> {
    /// O `mod titan_servidor` e o `fn main`.
    pub fn emitir(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "/// O servidor do Titan Web (T130): um handler por rota e o roteador.\n\
             #[allow(unused_imports, unused_mut, unused_variables, clippy::all)]\n\
             mod {MOD} {{\n\
             {INDENT}use super::*;\n\n"
        ));
        let openapi = super::openapi::documento(
            self.rotas,
            self.titulo,
            &super::openapi::Tipos {
                records: self.records,
                enums: self.enums,
            },
        );
        out.push_str(&self.app(openapi.is_some()));
        out.push_str(&self.tabela());
        if let Some(doc) = &openapi {
            out.push_str(&format!(
                "{INDENT}/// O documento OpenAPI 3.1 das `rotas api` (T131).\n{INDENT}pub const OPENAPI: &str = {doc:?};\n"
            ));
        }
        for (i, rota) in self.rotas.iter().enumerate() {
            out.push('\n');
            out.push_str(&self.handler(i, rota));
        }
        out.push_str(&self.enums_do_formulario());
        out.push_str(&self.tabela_de_tarefas());
        out.push_str("}\n\n");
        let openapi_braco = if openapi.is_some() {
            format!("{INDENT}{INDENT}Some(\"openapi\") => print!(\"{{}}\", {MOD}::OPENAPI),\n")
        } else {
            format!(
                "{INDENT}{INDENT}Some(\"openapi\") => {{\n\
                 {INDENT}{INDENT}{INDENT}eprintln!(\"este programa não tem `rotas api`, e só elas entram no documento OpenAPI.\");\n\
                 {INDENT}{INDENT}{INDENT}std::process::exit(1);\n\
                 {INDENT}{INDENT}}}\n"
            )
        };
        // T152: quem usa o banco o abre ao subir. T153: e confere que as
        // migrações do binário estão aplicadas, e ganha `migracao`.
        let usa = |i: &Inferido| i.efeitos.le || i.efeitos.escreve;
        let usa_o_banco = self.efeitos.funcs.values().any(usa)
            || self.efeitos.metodos.values().any(|(_, i)| usa(i))
            || !self.tarefas.is_empty();
        // T176: e quem guarda arquivos confere o destino deles.
        let i3 = INDENT.repeat(3);
        let mut preparo = String::new();
        if usa_o_banco {
            preparo.push_str(ABRE_O_BANCO);
            // T193: é ele que o `/_titan/pronto` confere.
            preparo.push_str(&format!("{i3}titan_web::prontidao::define(|| Box::pin(titan_db::responde()));\n"));
        }
        if self.opcoes.arquivos {
            preparo.push_str(&format!("{i3}titan_arquivos::prepara().await?;\n"));
        }
        if self.opcoes.email {
            preparo.push_str(&format!("{i3}titan_email::prepara()?;\n"));
        }
        // T185: a configuração dos provedores, sem falar com eles.
        if !self.opcoes.oidc.is_empty() {
            let lista: String = self
                .opcoes
                .oidc
                .iter()
                .map(|p| {
                    format!(
                        "{i3}{INDENT}titan_oidc::Declarado {{ nome: {:?}, emissor: {:?}, cliente: {:?}, escopos: {:?} }},\n",
                        p.nome, p.emissor, p.cliente, p.escopos
                    )
                })
                .collect();
            preparo.push_str(&format!("{i3}titan_oidc::prepara(&[\n{lista}{i3}])?;\n"));
        }
        if self.usa_url {
            preparo.push_str(&format!("{i3}titan_web::confere_url()?;\n"));
        }
        // T178: a fila existe, antes de qualquer trabalho.
        if !self.tarefas.is_empty() {
            preparo.push_str(&format!("{i3}titan_tarefas::confere().await?;\n"));
        }
        // T184: os idiomas do programa, antes de tudo.
        let idiomas = if self.opcoes.idiomas.is_empty() {
            String::new()
        } else {
            format!("{INDENT}titan_web::idioma::define_disponiveis(crate::TITAN_IDIOMAS);\n")
        };
        // T188: no executável de testes, o `main` roda os testes.
        if !self.opcoes.testes.is_empty() {
            let migra = if self.tarefas.is_empty() { "comando_de_migracao" } else { "comando_de_migracao_com_fila" };
            let programa = ProgramaEmTeste {
                inicio: idiomas,
                ambiente: self.ambiente_dos_testes(),
                prepara: preparo,
                migra: usa_o_banco.then_some(migra),
                servidor: Some(MOD),
                tarefas: !self.tarefas.is_empty(),
            };
            out.push_str(&main_de_testes(self.opcoes.testes, self.efeitos, &programa));
            return out;
        }
        let iniciar = if !self.tarefas.is_empty() {
            format!(
                "titan_web::iniciar_com_fundo({MOD}::app(), async {{\n{preparo}{i3}Ok(())\n{INDENT}{INDENT}}}, titan_tarefas::trabalha({MOD}::TAREFAS))"
            )
        } else if preparo.is_empty() {
            format!("titan_web::iniciar({MOD}::app())")
        } else {
            format!("titan_web::iniciar_com({MOD}::app(), async {{\n{preparo}{i3}Ok(())\n{INDENT}{INDENT}}})")
        };
        let (migracao_braco, mut comandos) = if usa_o_banco {
            (
                format!(
                    "{INDENT}{INDENT}Some(\"migracao\") => std::process::exit(titan_db::comando_de_migracao{}(crate::TITAN_MIGRACOES, &args[1..])),\n",
                    if self.tarefas.is_empty() { "" } else { "_com_fila" }
                ),
                "`servir` (o padrão), `rotas`, `openapi`, `saude` ou `migracao`".to_string(),
            )
        } else {
            (
                String::new(),
                "`servir` (o padrão), `rotas`, `openapi` ou `saude`".to_string(),
            )
        };
        let trabalhar_braco = if self.tarefas.is_empty() {
            String::new()
        } else {
            comandos = comandos.replacen(" ou ", ", ", 1);
            comandos.push_str(" ou `trabalhar`");
            format!(
                "{INDENT}{INDENT}Some(\"trabalhar\") => titan_web::trabalhar(async {{\n{preparo}{i3}Ok(())\n{INDENT}{INDENT}}}, titan_tarefas::trabalha_so({MOD}::TAREFAS)),\n"
            )
        };
        // T154: `semear` abre o banco, confere as migrações e roda a
        // `semear()` protegida, numa transação se ela escreve.
        let semear_braco = match self.opcoes.sementes {
            None => String::new(),
            Some(modulo) => {
                comandos = comandos.replacen(" ou ", ", ", 1);
                comandos.push_str(" ou `semear`");
                let alvo = Alvo { modulo: Some(modulo.to_string()), nome: "semear".to_string() };
                let i4 = INDENT.repeat(3);
                let mut corpo = preparo;
                if self.efeitos(&self.funcao(&alvo).1).estado {
                    corpo.push_str(&format!("{i4}let estado = titan_web::compartilhar(crate::Estado::novo());\n"));
                }
                corpo.push_str(&format!("{i4}titan_web::resultado_das_sementes({})\n", self.chamada(&alvo, &[], None)));
                format!(
                    "{INDENT}{INDENT}Some(\"semear\") => std::process::exit(titan_web::semear(async {{\n{corpo}{INDENT}{INDENT}}})),\n"
                )
            }
        };
        out.push_str(&format!(
            "fn main() {{\n\
             {idiomas}\
             {INDENT}let args: Vec<String> = std::env::args().skip(1).collect();\n\
             {INDENT}match args.first().map(String::as_str) {{\n\
             {INDENT}{INDENT}None | Some(\"servir\") => {iniciar},\n\
             {INDENT}{INDENT}Some(\"rotas\") => print!(\"{{}}\", {MOD}::TABELA),\n\
             {INDENT}{INDENT}Some(\"saude\") => std::process::exit(titan_web::prontidao::saude()),\n\
             {openapi_braco}\
             {migracao_braco}\
             {semear_braco}\
             {trabalhar_braco}\
             {INDENT}{INDENT}Some(outro) => {{\n\
             {INDENT}{INDENT}{INDENT}eprintln!(\"comando desconhecido '{{outro}}': use {comandos}.\");\n\
             {INDENT}{INDENT}{INDENT}std::process::exit(2);\n\
             {INDENT}{INDENT}}}\n\
             {INDENT}}}\n\
             }}\n"
        ));
        out
    }

    /// T189: o que os provedores do `[web.oidc]` exigem ao subir. Nenhum
    /// teste fala com eles.
    fn ambiente_dos_testes(&self) -> Vec<(String, &'static str)> {
        let mut ambiente = Vec::new();
        for p in self.opcoes.oidc {
            let nome = p.nome.to_ascii_uppercase();
            ambiente.push((format!("TITAN_OIDC_{nome}_SEGREDO"), "segredo-de-teste"));
            if p.emissor.is_none() {
                ambiente.push((format!("TITAN_OIDC_{nome}_EMISSOR"), "https://provedor.invalid"));
            }
            if p.cliente.is_none() {
                ambiente.push((format!("TITAN_OIDC_{nome}_CLIENTE"), "cliente-de-teste"));
            }
        }
        ambiente
    }

    /// `app()`: as rotas agrupadas por caminho, na ordem da declaração.
    fn app(&self, documentado: bool) -> String {
        let mut caminhos: Vec<&str> = Vec::new();
        let mut por_caminho: HashMap<&str, Vec<String>> = HashMap::new();
        for (i, rota) in self.rotas.iter().enumerate() {
            let caminho = rota.caminho.as_str();
            if !por_caminho.contains_key(caminho) {
                caminhos.push(caminho);
            }
            let metodos = por_caminho.entry(caminho).or_default();
            // O primeiro método é a função de `routing`; os outros, métodos
            // do `MethodRouter` que ela devolve.
            metodos.push(if metodos.is_empty() {
                format!("titan_web::axum::routing::{}(rota_{i})", rota.metodo.palavra())
            } else {
                format!("{}(rota_{i})", rota.metodo.palavra())
            });
        }
        let mut out = format!("{INDENT}/// O aplicativo: as rotas e os middlewares padrão.\n{INDENT}pub fn app() -> titan_web::axum::Router {{\n");
        // T175: o limite das rotas com arquivo, antes das camadas do app.
        if self.rotas.iter().any(|r| r.envio) {
            let limite = match self.opcoes.limite_de_envio {
                Some(n) => n.to_string(),
                None => "titan_web::arquivo::LIMITE_DE_ENVIO_PADRAO".to_string(),
            };
            out.push_str(&format!("{INDENT}{INDENT}titan_web::arquivo::define_limite_de_envio({limite});\n"));
        }
        out.push_str(&format!("{INDENT}{INDENT}let rotas = titan_web::axum::Router::new()"));
        for caminho in caminhos {
            out.push_str(&format!(
                "\n{INDENT}{INDENT}{INDENT}.route({caminho:?}, {})",
                por_caminho[caminho].join(".")
            ));
        }
        if self.estado {
            out.push_str(&format!(
                "\n{INDENT}{INDENT}{INDENT}.with_state(titan_web::compartilhar(crate::Estado::novo()))"
            ));
        }
        // T139/T140: os módulos das telas e das ilhas e o runtime JS,
        // embutidos (o driver acrescenta `TITAN_CLIENTE` ao fim do arquivo;
        // vazio num servidor sem tela nem ilha).
        out.push_str(&format!(";\n{INDENT}{INDENT}let rotas = titan_web::com_cliente(rotas, &crate::TITAN_CLIENTE)"));
        if documentado {
            out.push_str(&format!(";\n{INDENT}{INDENT}let rotas = titan_web::com_documentacao(rotas, OPENAPI)"));
        }
        // T166: o erro vira página para quem pede HTML, menos nas `rotas
        // api`, que ficam em JSON.
        let mut api: Vec<&str> = self
            .rotas
            .iter()
            .filter(|r| r.tipo == TipoDeRotas::Api)
            .map(|r| r.caminho.as_str())
            .collect();
        api.sort_unstable();
        api.dedup();
        let pagina = if self.pagina_de_erro.is_some() { "Some(pagina_de_erro_titan)" } else { "None" };
        out.push_str(&format!(
            ";\n{INDENT}{INDENT}titan_web::app_com_erros(rotas, titan_web::PaginasDeErro {{ api: &{api:?}, \
             prefixos_api: &{:?}, pagina: {pagina}, cliente: &crate::TITAN_CLIENTE }})\n{INDENT}}}\n\n",
            self.prefixos_api
        ));
        if let Some(p) = self.pagina_de_erro {
            out.push_str(&self.pagina_de_erro(p));
        }
        out
    }

    /// `erro -> f` (T166): a função chamada pela camada das páginas de erro,
    /// que apanha o erro de execução e registra a falha com o id.
    fn pagina_de_erro(&self, p: &PaginaDeErro) -> String {
        let (caminho, chave) = self.funcao(&p.funcao);
        let (desenha, _) = self.funcao(&p.render);
        let falivel = if self.efeitos(&chave).falivel { ".map_err(|e| e.mensagem)?" } else { "" };
        format!(
            "{INDENT}/// T166: a página de erro do programa (`erro -> {}`).\n\
             {INDENT}fn pagina_de_erro_titan(status: u16, mensagem: &str, id: &str) -> Result<String, String> {{\n\
             {INDENT}{INDENT}let mut v_titan = {caminho}(i64::from(status), mensagem.to_string(), id.to_string()){falivel};\n\
             {INDENT}{INDENT}Ok({desenha}(&mut v_titan, String::new()))\n\
             {INDENT}}}\n\n",
            p.funcao
        )
    }

    /// T178: uma função por tarefa e a tabela delas. A função lê os
    /// argumentos da fila, chama a do programa e tira a tarefa da fila; se a
    /// do programa escreve no banco, na mesma transação.
    fn tabela_de_tarefas(&self) -> String {
        if self.tarefas.is_empty() {
            return String::new();
        }
        let (i2, i3) = (INDENT.repeat(2), INDENT.repeat(3));
        let mut out = String::new();
        let mut linhas = String::new();
        for (i, t) in self.tarefas.iter().enumerate() {
            let (caminho, chave) = self.funcao(&t.alvo);
            let efeitos = self.efeitos(&chave);
            let mut le = String::new();
            let mut args = Vec::new();
            if !t.parametros.is_empty() {
                let nomes: Vec<String> = (0..t.parametros.len()).map(|k| format!("mut a_{k}")).collect();
                let tipos: Vec<String> = t.parametros.iter().map(|(_, ty)| rust_type_name(ty, self.qual)).collect();
                le = format!(
                    "{i3}let ({},) = titan_tarefas::argumentos::<({},)>(&t_titan)?;\n",
                    nomes.join(", "),
                    tipos.join(", ")
                );
                for (k, (_, ty)) in t.parametros.iter().enumerate() {
                    args.push(if is_composite(ty) { format!("&mut a_{k}") } else { format!("a_{k}") });
                }
            }
            let chamada = format!(
                "{caminho}({}){}{};",
                args.join(", "),
                if efeitos.assincrono { ".await" } else { "" },
                if efeitos.falivel { "?" } else { "" }
            );
            let corpo = if efeitos.escreve {
                format!("titan_db::transacao(async move {{ {chamada} titan_tarefas::conclui(&t_titan).await }}).await")
            } else {
                format!("{chamada}\n{i3}titan_tarefas::conclui(&t_titan).await")
            };
            out.push_str(&format!(
                "\n{INDENT}/// Tarefa {} → {}\n\
                 {INDENT}fn tarefa_{i}(t_titan: titan_tarefas::Tomada) -> titan_tarefas::Andamento {{\n\
                 {i2}Box::pin(titan_web::protegido(titan_web::idioma::na_tarefa(async move {{\n{le}{i3}{corpo}\n{i2}}})))\n{INDENT}}}\n",
                t.nome, t.alvo
            ));
            let quando = match &t.quando {
                QuandoRoda::NaFila => "Fila".to_string(),
                QuandoRoda::ACada(s) => format!("ACada({s})"),
                QuandoRoda::TodoDia(h, m) => format!("TodoDia({h}, {m})"),
            };
            linhas.push_str(&format!(
                "{i2}titan_tarefas::Tarefa {{ nome: {:?}, quando: titan_tarefas::Quando::{quando}, roda: tarefa_{i} }},\n",
                t.nome
            ));
        }
        out.push_str(&format!(
            "\n{INDENT}/// As tarefas do programa (T178).\n\
             {INDENT}pub static TAREFAS: &[titan_tarefas::Tarefa] = &[\n{linhas}{INDENT}];\n"
        ));
        out
    }

    /// T159: os enums sem dados chegam de um formulário, ou da query (T182),
    /// pelo nome da variante. Só num programa que os recebe assim.
    fn enums_do_formulario(&self) -> String {
        let recebe_query = self
            .rotas
            .iter()
            .any(|r| r.parametros.iter().any(|p| matches!(p.origem, Origem::Query | Origem::QueryRecord)));
        let recebe_formulario = self
            .rotas
            .iter()
            .any(|r| r.envio || r.tipo == TipoDeRotas::Web && r.parametros.iter().any(|p| p.origem == Origem::Corpo));
        if !recebe_formulario && !recebe_query {
            return String::new();
        }
        let mut nomes: Vec<&String> = self.enums.keys().collect();
        nomes.sort();
        let mut out = String::new();
        for nome in nomes {
            let variantes = &self.enums[nome];
            if variantes.is_empty() || variantes.iter().any(|(_, campos)| !campos.is_empty()) {
                continue;
            }
            let caminho = self.qual.caminho(nome);
            let lista: Vec<&str> = variantes.iter().map(|(v, _)| v.as_str()).collect();
            let quais = match lista.as_slice() {
                [um] => um.to_string(),
                [resto @ .., ultimo] => format!("{} ou {ultimo}", resto.join(", ")),
                [] => String::new(),
            };
            let i2 = INDENT.repeat(2);
            let i3 = INDENT.repeat(3);
            let i4 = INDENT.repeat(4);
            if recebe_query {
                let ramos: String =
                    lista.iter().map(|v| format!("{i4}{v:?} => Some({caminho}::{v}),\n")).collect();
                out.push_str(&format!(
                    "\n{INDENT}impl titan_web::DaQuery for {caminho} {{\n\
                     {i2}const TIPO: &'static str = \"{nome} ({quais})\";\n\
                     {i2}fn vazio() -> Self {{\n{i3}{caminho}::{}\n{i2}}}\n\
                     {i2}fn converte(texto: Option<&str>) -> Result<Self, String> {{\n\
                     {i3}titan_web::obrigatorio(texto, |t| match t {{\n{ramos}{i4}_ => None,\n{i3}}}, Self::TIPO)\n\
                     {i2}}}\n{INDENT}}}\n",
                    lista[0]
                ));
            }
            if !recebe_formulario {
                continue;
            }
            out.push_str(&format!(
                "\n{INDENT}impl titan_web::DoFormulario for {caminho} {{\n\
                 {i2}fn de_valores(valores: &[&str]) -> Result<Self, String> {{\n\
                 {i3}match valores.last().copied().unwrap_or_default() {{\n"
            ));
            for v in &lista {
                out.push_str(&format!("{i4}{v:?} => Ok({caminho}::{v}),\n"));
            }
            out.push_str(&format!(
                "{i4}outro => Err(format!(\"esperava {nome} ({quais}), veio {{outro:?}}\")),\n{i3}}}\n{i2}}}\n{INDENT}}}\n"
            ));
        }
        out
    }

    /// T159: o record do corpo montado de um formulário, campo a campo, com
    /// o `padrao` de cada um; `None` quando o record não cabe num formulário
    /// (tem record, map ou lista de record).
    fn record_do_formulario(&self, ty: &Type) -> Option<String> {
        let Type::Record { name, .. } = ty else {
            return None;
        };
        let caminho = self.qual.caminho(name);
        let info = self.records.get(name)?;
        let escalar = |t: &Type| {
            matches!(
                t,
                Type::Integer | Type::Float | Type::Decimal | Type::Data | Type::DataHora | Type::Boolean | Type::String
            ) || matches!(t, Type::Sum { name, .. } if self.enums.get(name).is_some_and(|vs| {
                !vs.is_empty() && vs.iter().all(|(_, c)| c.is_empty())
            }))
        };
        let cabe = |t: &Type| {
            crate::regras::campo_de_arquivo(t)
                || match t {
                    Type::Option { base } | Type::Array { elem: base } => escalar(base),
                    t => escalar(t),
                }
        };
        if !info.fields.iter().all(|(_, t)| cabe(t)) {
            return None;
        }
        if info.fields.is_empty() {
            return Some(format!("{caminho} {{}}"));
        }
        // T175: um campo de arquivo só existe num envio multipart.
        let mut lets = String::new();
        let mut variaveis = Vec::new();
        let mut campos = Vec::new();
        // Quando algum campo não se leu, as regras dos outros ainda valem.
        let mut conferidos = Vec::new();
        let mut confere = String::new();
        for (i, (campo, t)) in info.fields.iter().enumerate() {
            let tipo = rust_type_name(t, self.qual);
            let regras = regras_do_campo_lido(&format!("f_{i}"), campo, t, info.regras.get(i).map_or(&[], |r| r));
            conferidos.push(if regras.is_empty() { "_".to_string() } else { format!("f_{i}") });
            confere.push_str(&regras);
            let tem_padrao = info.regras.get(i).is_some_and(|r| crate::regras::padrao(r).is_some());
            let valor = if crate::regras::campo_de_arquivo(t) {
                format!("pedido.arquivo::<{tipo}>({campo:?}, &mut erros)")
            } else if tem_padrao {
                format!("pedido.formulario_padrao::<{tipo}>({campo:?}, &mut erros, {caminho}::titan_padrao_{campo})")
            } else {
                format!("pedido.formulario::<{tipo}>({campo:?}, &mut erros)")
            };
            lets.push_str(&format!("let f_{i} = {valor}; "));
            variaveis.push(format!("f_{i}"));
            campos.push(format!("{}: c_{i}", ident(campo)));
        }
        let variaveis = variaveis.join(", ");
        let padroes: Vec<String> = (0..info.fields.len()).map(|i| format!("Some(c_{i})")).collect();
        Some(format!(
            "{{ {lets}match ({variaveis},) {{ ({},) => {caminho} {{ {} }}, \
             ({},) => {{ {confere}return titan_web::invalido(&erros) }} }} }}",
            padroes.join(", "),
            campos.join(", "),
            conferidos.join(", ")
        ))
    }

    /// `TABELA`: o que `./app rotas` imprime.
    fn tabela(&self) -> String {
        let texto = tabela_de_rotas(self.rotas);
        format!("{INDENT}/// A tabela de rotas, para `./app rotas`.\n{INDENT}pub const TABELA: &str = {texto:?};\n")
    }

    /// O caminho Rust de uma função Titan, e a chave dela na tabela de
    /// efeitos.
    fn funcao(&self, alvo: &Alvo) -> (String, (Option<String>, String)) {
        let modulo = alvo.modulo.as_deref().or(self.principal);
        let caminho = match modulo {
            Some(m) => format!("crate::{}::{}", ident(m), mangle_fn_name(&alvo.nome)),
            None => format!("super::{}", mangle_fn_name(&alvo.nome)),
        };
        (caminho, (modulo.map(str::to_string), alvo.nome.clone()))
    }

    fn efeitos(&self, chave: &(Option<String>, String)) -> Efeitos {
        self.efeitos
            .funcs
            .get(chave)
            .map(|i| i.efeitos)
            .unwrap_or_default()
    }

    /// A chamada de uma função Titan, protegida: uma expressão que vale
    /// `Result<Result<T, titan_runtime::Erro>, String>`.
    ///
    /// Com `render` (T137), o valor devolvido é desenhado ali dentro, ainda
    /// protegido: um erro no template responde 500, como no controlador.
    ///
    /// Numa tela (T139), o valor é desenhado só quando o navegador não pediu
    /// as props (`quer_props_titan`), e a chamada vale o par (props, HTML).
    fn chamada(&self, alvo: &Alvo, args: &[String], render: Option<(&Alvo, bool, bool)>) -> String {
        let (caminho, chave) = self.funcao(alvo);
        let efeitos = self.efeitos(&chave);
        let mut args = args.to_vec();
        if efeitos.estado {
            args.push("estado_titan".to_string());
        }
        let mut chamada = format!("{caminho}({})", args.join(", "));
        if efeitos.assincrono {
            chamada.push_str(".await");
        }
        if let Some((render, opcional, true)) = render {
            let (desenha, _) = self.funcao(render);
            let valor = if efeitos.falivel { format!("{chamada}?") } else { chamada };
            let par = |v: &str| {
                format!(
                    "{{ let h_titan = if quer_props_titan {{ None }} else {{ Some({desenha}(&mut {v}, String::new())) }}; ({v}, h_titan) }}"
                )
            };
            chamada = if opcional {
                format!(
                    "{{ let v_titan = {valor}; Ok::<_, titan_runtime::Erro>(v_titan.map(|mut p| {})) }}",
                    par("p")
                )
            } else {
                format!("{{ let mut v_titan = {valor}; Ok::<_, titan_runtime::Erro>({}) }}", par("v_titan"))
            };
        } else if let Some((render, opcional, false)) = render {
            let (desenha, _) = self.funcao(render);
            let valor = if efeitos.falivel { format!("{chamada}?") } else { chamada };
            chamada = if opcional {
                format!(
                    "{{ let v_titan = {valor}; Ok::<_, titan_runtime::Erro>(v_titan.map(|mut p| {desenha}(&mut p, String::new()))) }}"
                )
            } else {
                format!(
                    "{{ let mut v_titan = {valor}; Ok::<_, titan_runtime::Erro>({desenha}(&mut v_titan, String::new())) }}"
                )
            };
        } else if !efeitos.falivel {
            chamada = format!("Ok::<_, titan_runtime::Erro>({chamada})");
        }
        // T152: quem escreve no banco roda numa transação. Ela fica dentro
        // do lock do estado: se a confirmação falhar, o estado também volta.
        if efeitos.escreve {
            chamada = format!("titan_db::transacao(async move {{ {chamada} }}).await");
        }
        if efeitos.estado {
            format!(
                "titan_web::com_estado(&estado, async move |estado_titan: &mut crate::Estado| {{ {chamada} }}).await"
            )
        } else {
            format!("titan_web::protegido(async move {{ {chamada} }}).await")
        }
    }

    fn handler(&self, i: usize, rota: &RotaChecada) -> String {
        let p = format!("{INDENT}{INDENT}");
        let mut out = format!(
            "{INDENT}/// {} {} → {}\n{INDENT}async fn rota_{i}(",
            rota.metodo.http(),
            rota.caminho,
            rota.controlador
        );
        if self.estado {
            out.push_str(
                "titan_web::axum::extract::State(estado): titan_web::axum::extract::State<titan_web::Compartilhado<crate::Estado>>, ",
            );
        }
        // T175: a rota com arquivo lê o `multipart/form-data`, com o limite
        // de envio do programa.
        out.push_str(if rota.envio {
            "titan_web::PedidoComArquivos(pedido): titan_web::PedidoComArquivos) -> titan_web::Resposta {\n"
        } else {
            "pedido: titan_web::Pedido) -> titan_web::Resposta {\n"
        });
        out.push_str(&format!("{p}let id_titan = pedido.id().to_string();\n"));
        // T139: o runtime do navegador, ao navegar, pede as props. Numa tela
        // elas vão em vez da página; numa rota que não é tela, o `204` diz ao
        // navegador para carregar a página inteira, sem rodar o controlador.
        if rota.tela {
            out.push_str(&format!("{p}let quer_props_titan = pedido.quer_props();\n"));
        } else if rota.metodo == Metodo::Get {
            out.push_str(&format!(
                "{p}if pedido.quer_props() {{\n{p}{INDENT}return titan_web::navegacao_completa();\n{p}}}\n"
            ));
        }

        // T161: a alteração traz o token CSRF da sessão — sempre, nas rotas
        // web; na API, quando veio com o cookie da sessão. Antes dos
        // middlewares, que podem ter efeitos.
        if matches!(rota.metodo, Metodo::Post | Metodo::Put | Metodo::Patch | Metodo::Delete) {
            let confere = if rota.tipo == TipoDeRotas::Web { "confere_csrf" } else { "confere_csrf_da_api" };
            out.push_str(&format!(
                "{p}if let Err(resposta) = pedido.{confere}() {{\n{p}{INDENT}return resposta;\n{p}}}\n"
            ));
            // T162: o envio de formulário que falhar com erros de campo
            // volta à página dele (o PRG).
            if rota.tipo == TipoDeRotas::Web {
                out.push_str(&format!("{p}pedido.prepara_reexibicao();\n"));
            }
        }

        // T172: quem fez a requisição, uma vez, antes dos middlewares. Sem
        // ele, a rota que o exige responde 303 para a de entrar (web) ou 401.
        let sem_usuario = match self.usuario {
            Some(u) => format!(
                "pedido.sem_usuario({}, {:?})",
                rota.tipo == TipoDeRotas::Web,
                u.entrar.as_deref()
            ),
            None => String::new(),
        };
        if let (Some(u), true) = (self.usuario, rota.usuario != UsoDoUsuario::Nenhum) {
            out.push_str(&format!(
                "{p}let mut req_titan = pedido.requisicao();\n\
                 {p}let usuario_titan: Option<{}> = match {} {{\n\
                 {p}{INDENT}Ok(Ok(u)) => u,\n\
                 {p}{INDENT}Ok(Err(erro)) => return titan_web::falha(&id_titan, &erro),\n\
                 {p}{INDENT}Err(mensagem) => return titan_web::falhou(&id_titan, &mensagem),\n\
                 {p}}};\n",
                rust_type_name(&u.tipo, self.qual),
                self.chamada(&u.funcao, &["&mut req_titan".to_string()], None)
            ));
            if rota.usuario == UsoDoUsuario::Exigido {
                out.push_str(&format!(
                    "{p}if usuario_titan.is_none() {{\n{p}{INDENT}return {sem_usuario};\n{p}}}\n"
                ));
            }
        }
        // O usuário para um parâmetro `U` (por `&mut`, como todo record) ou
        // `U?` (por valor).
        let do_usuario = |opcional: bool| {
            if opcional {
                "usuario_titan.clone()".to_string()
            } else {
                format!("match usuario_titan.clone() {{ Some(u) => u, None => return {sem_usuario} }}")
            }
        };

        // 1. Middlewares.
        for m in &rota.middlewares {
            let mut args = Vec::new();
            for (k, arg) in m.args.iter().enumerate() {
                let (valor, passa) = match arg {
                    ArgDeMiddleware::Requisicao => ("pedido.requisicao()".to_string(), true),
                    ArgDeMiddleware::Usuario => (do_usuario(false), true),
                    ArgDeMiddleware::UsuarioOpcional => (do_usuario(true), false),
                };
                out.push_str(&format!("{p}let mut m_{k}_titan = {valor};\n"));
                args.push(if passa { format!("&mut m_{k}_titan") } else { format!("m_{k}_titan") });
            }
            out.push_str(&format!(
                "{p}match {} {{\n\
                 {p}{INDENT}Ok(Ok(Some(resposta))) => return resposta,\n\
                 {p}{INDENT}Ok(Ok(None)) => {{}}\n\
                 {p}{INDENT}Ok(Err(erro)) => return titan_web::falha(&id_titan, &erro),\n\
                 {p}{INDENT}Err(mensagem) => return titan_web::falhou(&id_titan, &mensagem),\n\
                 {p}}}\n",
                self.chamada(&m.alvo, &args, None)
            ));
        }

        // 2. Parâmetros.
        let mut args = Vec::new();
        let mut validar = Vec::new();
        // T159: o `_metodo` de um formulário só vale nas rotas web.
        if rota.tipo == TipoDeRotas::Api && matches!(rota.metodo, Metodo::Put | Metodo::Patch | Metodo::Delete) {
            out.push_str(&format!(
                "{p}if pedido.sobreposto() {{\n{p}{INDENT}return titan_web::metodo_de_formulario_na_api();\n{p}}}\n"
            ));
        }
        let formulario = rota.tipo == TipoDeRotas::Web;
        let tem_query = rota.parametros.iter().any(|q| {
            matches!(q.origem, Origem::Query | Origem::QueryRecord)
                || ((formulario || rota.envio) && q.origem == Origem::Corpo)
        });
        if tem_query {
            out.push_str(&format!("{p}let mut erros = std::collections::HashMap::new();\n"));
        }
        for param in &rota.parametros {
            let var = format!("p_{}", param.nome);
            let tipo = rust_type_name(&param.ty, self.qual);
            let valor = match param.origem {
                Origem::Caminho => {
                    let metodo = if param.ty == Type::Integer {
                        "caminho_inteiro"
                    } else {
                        "caminho_texto"
                    };
                    format!(
                        "match pedido.{metodo}({:?}) {{ Ok(v) => v, Err(r) => return r }}",
                        param.nome
                    )
                }
                Origem::Requisicao => "pedido.requisicao()".to_string(),
                Origem::Usuario => do_usuario(false),
                Origem::UsuarioOpcional => do_usuario(true),
                // T175: o record com arquivo só vem de um envio, na web e na
                // API.
                Origem::Corpo if rota.envio => {
                    let nome = match &param.ty {
                        Type::Record { name, .. } => name.as_str(),
                        _ => "",
                    };
                    let do_envio = self.record_do_formulario(&param.ty).expect("o checker conferiu os campos do envio");
                    format!(
                        "if pedido.e_formulario() {{ {do_envio} }} else {{ return titan_web::arquivo::so_multipart({nome:?}) }}"
                    )
                }
                // T159: numa rota web, o corpo também vem de um formulário.
                Origem::Corpo if formulario => {
                    let do_formulario = self.record_do_formulario(&param.ty).unwrap_or_else(|| {
                        let nome = match &param.ty {
                            Type::Record { name, .. } => name.as_str(),
                            _ => "",
                        };
                        format!("return titan_web::so_json({nome:?})")
                    });
                    format!(
                        "if pedido.e_formulario() {{ {do_formulario} }} else {{ match pedido.corpo() {{ Ok(v) => v, Err(r) => return r }} }}"
                    )
                }
                Origem::Corpo => "match pedido.corpo() { Ok(v) => v, Err(r) => return r }".to_string(),
                Origem::Query => format!("pedido.query({:?}, &mut erros)", param.nome),
                Origem::QueryRecord => self.record_da_query(&param.ty),
            };
            out.push_str(&format!("{p}let mut {var}: {tipo} = {valor};\n"));
            if let Type::Record { name, .. } = &param.ty
                && self.records.get(name).is_some_and(|r| r.validavel)
            {
                validar.push((var.clone(), self.qual.caminho(name)));
            }
            args.push(if is_composite(&param.ty) {
                format!("&mut {var}")
            } else {
                var
            });
        }
        if tem_query {
            out.push_str(&format!(
                "{p}if !erros.is_empty() {{\n{p}{INDENT}return titan_web::invalido(&erros);\n{p}}}\n"
            ));
        }
        for (var, record) in validar {
            out.push_str(&format!(
                "{p}let erros_titan = {record}::titan_validar(&mut {var});\n\
                 {p}if !erros_titan.is_empty() {{\n{p}{INDENT}return titan_web::invalido(&erros_titan);\n{p}}}\n"
            ));
        }

        // 3 e 4. A chamada e a resposta.
        let converte = match &rota.retorno {
            RetornoDeRota::Nada => "|_| titan_web::sem_conteudo()",
            RetornoDeRota::Resposta => "|r| r",
            RetornoDeRota::RespostaOpcional => "|r: Option<titan_web::Resposta>| r.unwrap_or_else(titan_web::nao_encontrado)",
            RetornoDeRota::Opcional(_) => "|v| titan_web::opcional(&v)",
            RetornoDeRota::Html => "|v: String| titan_web::html(&v)",
            // `cria` de um `recurso` responde 201 Created, como o REST pede.
            RetornoDeRota::Json(_) if rota.acao.as_deref() == Some("cria") => {
                "|v| titan_web::criado(&v)"
            }
            RetornoDeRota::Json(_) => "|v| titan_web::json_de(&v)",
            // Um documento inteiro ganha o CSS dos componentes no `<head>`.
            RetornoDeRota::Componente { opcional: false, .. } => "|v: String| titan_web::pagina(&v, &crate::TITAN_CLIENTE)",
            RetornoDeRota::Componente { opcional: true, .. } => {
                "|v: Option<String>| match v { Some(h) => titan_web::pagina(&h, &crate::TITAN_CLIENTE), \
                 None => titan_web::nao_encontrado() }"
            }
        };
        let converte = match &rota.retorno {
            RetornoDeRota::Componente { tipo, render, opcional } if rota.tela => {
                let modulo = render.modulo.as_deref().or(self.principal).unwrap_or(self.titulo);
                let componente = match tipo {
                    Type::Record { name, .. } => name.as_str(),
                    _ => "",
                };
                let funcao = if *opcional { "tela_opcional" } else { "tela" };
                format!("|r| titan_web::{funcao}(r, {:?}, {componente:?}, &crate::TITAN_CLIENTE)", format!("{modulo}.js"))
            }
            _ => converte.to_string(),
        };
        let render = match &rota.retorno {
            RetornoDeRota::Componente { render, opcional, .. } => Some((render, *opcional, rota.tela)),
            _ => None,
        };
        out.push_str(&format!(
            "{p}let resultado = {};\n{p}titan_web::responde(&id_titan, resultado, {converte})\n{INDENT}}}\n",
            self.chamada(&rota.controlador, &args, render)
        ));
        out
    }

    /// Um record montado da query, campo a campo; o campo com `padrao`
    /// (T118) que não veio recebe o padrão.
    fn record_da_query(&self, ty: &Type) -> String {
        let Type::Record { name, .. } = ty else {
            unreachable!("o checker só marca QueryRecord em parâmetro record")
        };
        let caminho = self.qual.caminho(name);
        let Some(info) = self.records.get(name) else {
            return format!("{caminho} {{}}");
        };
        let campos: Vec<String> = info
            .fields
            .iter()
            .enumerate()
            .map(|(i, (campo, _))| {
                let tem_padrao = info
                    .regras
                    .get(i)
                    .is_some_and(|r| crate::regras::padrao(r).is_some());
                let valor = if tem_padrao {
                    format!(
                        "pedido.query_padrao({campo:?}, &mut erros, {caminho}::titan_padrao_{campo})"
                    )
                } else {
                    format!("pedido.query({campo:?}, &mut erros)")
                };
                format!("{}: {valor}", ident(campo))
            })
            .collect();
        format!("{caminho} {{ {} }}", campos.join(", "))
    }
}
