//! Checagem da declaração `rotas` (Titan Web, T129).
//!
//! Transforma as declarações `rotas` do módulo principal numa tabela plana
//! ([`RotaChecada`]): cada rota com o caminho completo (prefixos somados),
//! os middlewares na ordem em que rodam, o controlador resolvido e, para
//! cada parâmetro dele, **de onde o valor vem** na requisição. É tudo o que
//! o codegen (T130) e o OpenAPI (T131) precisam, sem olhar a AST de novo.
//!
//! As regras, em ordem de leitura da requisição:
//!
//! - um parâmetro com o nome de um `{param}` do caminho vem do caminho, e
//!   precisa ser `integer` ou `string`;
//! - um `web.Requisicao` é a requisição inteira;
//! - um record vem do corpo JSON (`post`, `put`, `patch`) ou da query
//!   (`get`, `delete`, e aí os campos são escalares);
//! - o resto, escalar ou `T?` de escalar, vem da query;
//! - com `usuario -> f` (T172), o parâmetro do tipo do usuário (`U` ou
//!   `U?`) é quem fez a requisição, e não vem dela.

use std::collections::HashMap;

use super::*;
use crate::ast::{FiltroDeAcoes, ItemDeRota, Metodo, Referencia, Rotas, TipoDeRotas};

/// `erro -> f` (T166): a função que devolve o componente da página de erro,
/// e o render dele.
#[derive(Debug, Clone, PartialEq)]
pub struct PaginaDeErro {
    pub loc: Loc,
    pub funcao: Alvo,
    pub render: Alvo,
}

/// `usuario -> f` (T172): a função que diz quem fez a requisição, o tipo do
/// usuário que ela devolve (`U`, de `U?`) e o caminho da rota de entrar, para
/// onde vai quem não entrou.
#[derive(Debug, Clone, PartialEq)]
pub struct ProvedorDeUsuario {
    pub loc: Loc,
    pub funcao: Alvo,
    pub tipo: Type,
    /// O caminho da rota `get` chamada `entrar` (ou `modulo.entrar`), se o
    /// programa a tem.
    pub entrar: Option<String>,
}

/// Um middleware de uma rota, com o que cada parâmetro dele recebe (T172).
#[derive(Debug, Clone, PartialEq)]
pub struct Middleware {
    pub alvo: Alvo,
    pub args: Vec<ArgDeMiddleware>,
}

impl std::fmt::Display for Middleware {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.alvo.fmt(f)
    }
}

/// O que um parâmetro de middleware recebe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgDeMiddleware {
    Requisicao,
    Usuario,
    UsuarioOpcional,
}

/// Se a rota precisa do usuário (T172): para quem não entrou, a rota que o
/// exige responde 303 para a de entrar (web) ou 401 (api).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsoDoUsuario {
    #[default]
    Nenhum,
    Opcional,
    Exigido,
}

/// Uma rota pronta para o codegen.
#[derive(Debug, Clone, PartialEq)]
pub struct RotaChecada {
    pub loc: Loc,
    pub tipo: TipoDeRotas,
    pub metodo: Metodo,
    /// O caminho completo, com os prefixos de `rotas` e dos grupos.
    pub caminho: String,
    /// Os middlewares, na ordem em que rodam (os de fora primeiro).
    pub middlewares: Vec<Middleware>,
    pub controlador: Alvo,
    /// Os parâmetros do controlador, na ordem da assinatura.
    pub parametros: Vec<ParametroDeRota>,
    pub retorno: RetornoDeRota,
    /// A ação, quando a rota veio de um `recurso` (`lista`, `mostra`...).
    pub acao: Option<String>,
    /// O nome da rota (T158), para `rota(nome, args)`: o controlador como
    /// está escrito na declaração (`detalhe`, `catalogo.todos`) ou, num
    /// `recurso`, o módulo e a ação (`produtos.mostra`).
    pub nome: String,
    /// `como tela` (T139): o navegador monta o componente por cima da
    /// página e navega entre as telas sem recarregar. O retorno é sempre
    /// um [`RetornoDeRota::Componente`] com props de forma JSON.
    pub tela: bool,
    /// `permite escrita` (T152): o `get` que escreve, dito na rota.
    pub permite_escrita: bool,
    /// O controlador ou um middleware escreve no banco (T152), preenchido
    /// depois dos efeitos. O servidor roda quem escreve numa transação.
    pub escreve: bool,
    /// O controlador ou um middleware recebe o usuário (T172).
    pub usuario: UsoDoUsuario,
    /// O record do corpo tem um `web.Arquivo` (T175): a rota recebe
    /// `multipart/form-data`, com o limite de envio do programa.
    pub envio: bool,
}

/// Um pedaço do caminho de uma rota, para `rota(nome, args)` (T158): o
/// texto fixo, ou o argumento de índice `n` (um `{param}`).
#[derive(Debug, Clone, PartialEq)]
pub enum ParteDaRota {
    Texto(String),
    Arg(usize),
}

/// O caminho de um `rota(...)`, preenchido pelo driver depois do módulo
/// principal (T158). O checker de um módulo de visão não conhece as rotas
/// (elas moram no principal, que o importa), e a árvore tipada não é
/// percorrida de novo: o nó leva esta célula, e o uso registrado também.
pub type CaminhoDaRota = std::sync::Arc<std::sync::OnceLock<Vec<ParteDaRota>>>;

/// Um `rota(nome, ...)` de um módulo, para o driver conferir (T158).
#[derive(Debug, Clone, PartialEq)]
pub struct UsoDeRota {
    pub loc: Loc,
    pub nome: String,
    /// O tipo e a posição de cada argumento, depois do nome.
    pub args: Vec<(Loc, Type)>,
    pub caminho: CaminhoDaRota,
}

/// Os pedaços de um caminho com os `{param}` trocados pelo índice do
/// argumento, na ordem.
fn partes_do_caminho(caminho: &str) -> Vec<ParteDaRota> {
    let mut partes = Vec::new();
    let mut texto = String::new();
    let mut n = 0;
    for (i, segmento) in caminho.split('/').enumerate() {
        if i > 0 {
            texto.push('/');
        }
        if segmento.starts_with('{') && segmento.ends_with('}') {
            if !texto.is_empty() {
                partes.push(ParteDaRota::Texto(std::mem::take(&mut texto)));
            }
            partes.push(ParteDaRota::Arg(n));
            n += 1;
        } else {
            texto.push_str(segmento);
        }
    }
    if !texto.is_empty() || partes.is_empty() {
        partes.push(ParteDaRota::Texto(texto));
    }
    partes
}

/// A distância de edição entre dois nomes, para sugerir o parecido.
pub(super) fn distancia(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut linha: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut anterior = linha[0];
        linha[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let atual = linha[j + 1];
            linha[j + 1] = if ca == *cb { anterior } else { 1 + anterior.min(atual).min(linha[j]) };
            anterior = atual;
        }
    }
    linha[b.len()]
}

/// Confere os `rota(...)` de um módulo contra as rotas do programa (T158)
/// e preenche o caminho de cada um. `rotas` é `None` num programa sem
/// `rotas`.
pub fn confere_usos_de_rota(usos: &[UsoDeRota], rotas: Option<&[RotaChecada]>) -> Vec<CheckError> {
    let mut erros = Vec::new();
    let erro = |loc: Loc, message: String| CheckError { message, loc };
    for uso in usos {
        let Some(rotas) = rotas else {
            erros.push(erro(
                uso.loc,
                "`rota(...)` monta o caminho de uma rota declarada em `rotas`, e este programa \
                 não tem `rotas`."
                    .to_string(),
            ));
            continue;
        };
        let achadas: Vec<&RotaChecada> = rotas.iter().filter(|r| r.nome == uso.nome).collect();
        let rota = match achadas.as_slice() {
            [rota] => *rota,
            [] => {
                let mut nomes: Vec<&str> = rotas.iter().map(|r| r.nome.as_str()).collect();
                nomes.sort();
                nomes.dedup();
                let parecidos: Vec<&str> = nomes
                    .iter()
                    .copied()
                    .filter(|n| distancia(n, &uso.nome) <= 2 || n.ends_with(&format!(".{}", uso.nome)))
                    .collect();
                let dica = if !parecidos.is_empty() {
                    format!("quis dizer {}?", lista_de_nomes(&parecidos))
                } else {
                    format!("as rotas do programa são {}.", lista_de_nomes(&nomes))
                };
                erros.push(erro(
                    uso.loc,
                    format!(
                        "não há rota com o nome '{}' (o nome é o controlador como está em \
                         `rotas`, e o `titan rotas` os mostra): {dica}",
                        uso.nome
                    ),
                ));
                continue;
            }
            varias => {
                let quais: Vec<String> = varias
                    .iter()
                    .map(|r| format!("{} {}", r.metodo.http(), r.caminho))
                    .collect();
                erros.push(erro(
                    uso.loc,
                    format!(
                        "o nome '{}' é de mais de uma rota ({}): o nome vem do controlador, \
                         então dê a cada rota a sua função.",
                        uso.nome,
                        quais.join(" e ")
                    ),
                ));
                continue;
            }
        };
        let params = parametros_do_caminho(&rota.caminho);
        if params.len() != uso.args.len() {
            let lista: Vec<String> = params.iter().map(|p| format!("{{{p}}}")).collect();
            let recebe = if params.is_empty() {
                "não tem parâmetros no caminho".to_string()
            } else {
                format!("recebe {} no caminho ({})", params.len(), lista.join(", "))
            };
            erros.push(erro(
                uso.loc,
                format!(
                    "a rota '{}' ({} {}) {recebe}, e `rota` recebeu {} argumento(s) depois do nome.",
                    uso.nome,
                    rota.metodo.http(),
                    rota.caminho,
                    uso.args.len()
                ),
            ));
            continue;
        }
        let mut ok = true;
        for (i, (p, (loc, ty))) in params.iter().zip(&uso.args).enumerate() {
            let esperado = rota
                .parametros
                .iter()
                .find(|q| q.origem == Origem::Caminho && &q.nome == p)
                .map(|q| q.ty.clone())
                .unwrap_or(Type::String);
            if *ty != esperado {
                ok = false;
                erros.push(erro(
                    *loc,
                    format!(
                        "o argumento {} de `rota(\"{}\", ...)` é o '{{{p}}}' de {}, que é {}; \
                         veio {}.",
                        i + 1,
                        uso.nome,
                        rota.caminho,
                        type_name(&esperado),
                        type_name(ty)
                    ),
                ));
            }
        }
        if ok {
            let _ = uso.caminho.set(partes_do_caminho(&rota.caminho));
        }
    }
    erros
}

pub(super) fn lista_de_nomes(nomes: &[&str]) -> String {
    let citados: Vec<String> = nomes.iter().map(|n| format!("'{n}'")).collect();
    match citados.as_slice() {
        [] => "nenhuma".to_string(),
        [um] => um.clone(),
        [resto @ .., ultimo] => format!("{} ou {ultimo}", resto.join(", ")),
    }
}

/// Uma função Titan nomeada por uma rota: `modulo` é o nome **real** do
/// módulo (o do manifesto, não o apelido do `import`), ou `None` para o
/// módulo principal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alvo {
    pub modulo: Option<String>,
    pub nome: String,
}

impl std::fmt::Display for Alvo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.modulo {
            Some(m) => write!(f, "{m}.{}", self.nome),
            None => write!(f, "{}", self.nome),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParametroDeRota {
    pub nome: String,
    pub ty: Type,
    pub origem: Origem,
}

/// De onde o valor de um parâmetro do controlador vem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origem {
    /// `{nome}` do caminho (`integer` ou `string`).
    Caminho,
    /// O `web.Requisicao` inteiro.
    Requisicao,
    /// O corpo JSON, como o record do parâmetro.
    Corpo,
    /// Os campos do record, cada um da query.
    QueryRecord,
    /// Um parâmetro da query com o nome do parâmetro.
    Query,
    /// O usuário de `usuario -> f` (T172); sem ele, a rota não roda.
    Usuario,
    /// O usuário, ou `nil` para quem não entrou.
    UsuarioOpcional,
}

/// O que o controlador devolve, e como isso vira resposta.
#[derive(Debug, Clone, PartialEq)]
pub enum RetornoDeRota {
    /// Sem retorno: 204.
    Nada,
    /// `web.Resposta`: a resposta como o controlador a montou.
    Resposta,
    /// `web.Resposta?` (T190): `nil` dá 404, como no `T?` e no componente.
    RespostaOpcional,
    /// `T?`: `nil` dá 404; o resto, JSON 200.
    Opcional(Type),
    /// `string` numa rota `web`: a página, em HTML.
    Html,
    /// Qualquer outro tipo com forma JSON: JSON 200.
    Json(Type),
    /// Um componente com `visao`, numa rota `web` (T137): a página que o
    /// servidor desenha com `render` (`titan_render_<nome>`). Com
    /// `opcional`, o controlador devolve `X?` e `nil` dá 404.
    Componente { tipo: Type, render: Alvo, opcional: bool },
}

/// As ações de um `recurso`: nome, método, sufixo do caminho e se só
/// existe em `rotas web` (os formulários).
const ACOES: [(&str, Metodo, &str, bool); 7] = [
    ("lista", Metodo::Get, "", false),
    ("novo", Metodo::Get, "/novo", true),
    ("cria", Metodo::Post, "", false),
    ("mostra", Metodo::Get, "/{id}", false),
    ("edita", Metodo::Get, "/{id}/editar", true),
    ("atualiza", Metodo::Put, "/{id}", false),
    ("remove", Metodo::Delete, "/{id}", false),
];

/// Caminhos que o servidor gerado já responde.
const RESERVADOS: [&str; 2] = ["/openapi.json", "/docs"];

/// E o que há debaixo de `/_titan`: os arquivos do cliente (T139), a saúde e
/// a prontidão (T193).
const DO_TITAN: &str = "/_titan";

/// O que vale para os itens de um bloco: o tipo, o prefixo e os
/// middlewares acumulados dos blocos de fora.
#[derive(Clone)]
struct Bloco {
    tipo: TipoDeRotas,
    prefixo: String,
    middlewares: Vec<Middleware>,
    /// O tipo do usuário de `usuario -> f` (T172).
    usuario: Option<Type>,
    /// Os componentes com `visao` do módulo principal (T137): os que uma
    /// rota `web` pode devolver como página sem passar pelos exports.
    paginas: std::rc::Rc<Vec<String>>,
    /// Dentro de um `grupo`, onde `erro -> f` não vale.
    no_grupo: bool,
}

/// Uma função resolvida: o alvo, os nomes e os tipos dos parâmetros, e os
/// tipos de retorno.
pub(super) struct Funcao {
    pub(super) alvo: Alvo,
    /// O módulo como a declaração o escreveu (o apelido do `import`), para
    /// o nome da rota (T158); `None` no módulo principal.
    escrito: Option<String>,
    pub(super) parametros: Vec<(String, Type)>,
    pub(super) retornos: Vec<Type>,
}

/// O papel de uma função do bloco `tarefas` em [`Checker::resolve_funcao`].
pub(super) const PAPEL_DE_TAREFA: &str = "a função de uma tarefa";

const PAPEL_DE_RECURSO: &str = "o recurso";

pub(super) fn tem_rotas(program: &Program) -> bool {
    program.iter().any(|n| matches!(n, TopLevel::TopLevelRotas(_)))
}

/// `prefixo` + `caminho`, sem `/` sobrando: a rota `"/"` dentro de
/// `"/api"` é `"/api"`.
fn junta(prefixo: &str, caminho: &str) -> String {
    match (prefixo.is_empty(), caminho) {
        (true, _) => caminho.to_string(),
        (false, "/") => prefixo.to_string(),
        (false, _) => format!("{prefixo}{caminho}"),
    }
}

/// Os nomes dos `{param}` do caminho, na ordem.
pub fn parametros_do_caminho(caminho: &str) -> Vec<String> {
    caminho
        .split('/')
        .filter_map(|s| s.strip_prefix('{').and_then(|r| r.strip_suffix('}')))
        .map(str::to_string)
        .collect()
}

/// A forma do caminho, sem os nomes dos parâmetros: `/a/{id}` e `/a/{x}`
/// são a mesma rota para o roteador.
fn forma(caminho: &str) -> String {
    caminho
        .split('/')
        .map(|s| if s.starts_with('{') { "{}" } else { s })
        .collect::<Vec<_>>()
        .join("/")
}

fn e_opaco_web(ty: &Type, nome: &str) -> bool {
    matches!(ty, Type::Opaque { module, name, .. } if module == "web" && name == nome)
}

fn e_escalar(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Integer
            | Type::Float
            | Type::Decimal
            | Type::Data
            | Type::DataHora
            | Type::Boolean
            | Type::String
    )
}

/// O mesmo record, pelo nome (os records são nominais).
fn mesmo_record(a: &Type, b: &Type) -> bool {
    matches!((a, b), (Type::Record { name: x, .. }, Type::Record { name: y, .. }) if x == y)
}

/// O que um parâmetro de tipo `ty` recebe do usuário de `usuario -> f`.
fn do_usuario(ty: &Type, usuario: Option<&Type>) -> Option<ArgDeMiddleware> {
    let u = usuario?;
    match ty {
        Type::Option { base } if mesmo_record(base, u) => Some(ArgDeMiddleware::UsuarioOpcional),
        t if mesmo_record(t, u) => Some(ArgDeMiddleware::Usuario),
        _ => None,
    }
}

impl Checker {
    /// `rota("nome", args)` (T158): o nome é um literal, e cada argumento,
    /// um `integer` ou uma `string` que vai no caminho. O resto (o nome
    /// existe, o número e o tipo dos argumentos) é conferido pelo driver.
    pub(super) fn check_uso_de_rota(&mut self, loc: Loc, args: &[Exp]) -> Option<TypedExp> {
        let Some(Exp::ExpString { value: nome, .. }) = args.first() else {
            self.error(
                loc,
                "o primeiro argumento de `rota` é o nome da rota, entre aspas, como o `titan \
                 rotas` o mostra: `rota(\"produtos.mostra\", p.id)`.",
            );
            return None;
        };
        let mut typed = Vec::new();
        let mut tipos = Vec::new();
        let mut ok = true;
        for (i, arg) in args[1..].iter().enumerate() {
            let Some(t) = self.check_exp(arg, None) else {
                ok = false;
                continue;
            };
            if !matches!(t.ty, Type::Integer | Type::String) {
                self.error(
                    t.loc,
                    format!(
                        "o argumento {} de `rota` vai no caminho e precisa ser integer ou string, \
                         não {}.",
                        i + 1,
                        type_name(&t.ty)
                    ),
                );
                ok = false;
                continue;
            }
            tipos.push((t.loc, t.ty.clone()));
            typed.push(t);
        }
        if !ok {
            return None;
        }
        let caminho = CaminhoDaRota::default();
        self.rotas_usadas.push(UsoDeRota {
            loc,
            nome: nome.clone(),
            args: tipos,
            caminho: caminho.clone(),
        });
        Some(TypedExp {
            loc,
            ty: Type::String,
            kind: TypedExpKind::Rota {
                nome: nome.clone(),
                args: typed,
                caminho,
            },
        })
    }

    /// Checa todas as `rotas` do programa e devolve a tabela, ou `None` se
    /// não há nenhuma (ou se estão fora do módulo principal).
    pub(super) fn check_rotas(&mut self, program: &Program) -> Option<TypedTopLevel> {
        let declaracoes: Vec<&Rotas> = program
            .iter()
            .filter_map(|n| match n {
                TopLevel::TopLevelRotas(r) => Some(r),
                _ => None,
            })
            .collect();
        let primeira = declaracoes.first()?.loc;
        if !self.principal {
            for r in &declaracoes {
                self.error(
                    r.loc,
                    "'rotas' só pode ser declarada no módulo principal do programa: é ele que \
                     vira o servidor.",
                );
            }
            return None;
        }
        let mut rotas = Vec::new();
        let paginas: std::rc::Rc<Vec<String>> = std::rc::Rc::new(
            program
                .iter()
                .filter_map(|n| match n {
                    TopLevel::TopLevelComponente(c) if c.visao.is_some() => Some(c.nome.clone()),
                    _ => None,
                })
                .collect(),
        );
        let mut pagina_de_erro = None;
        let mut erro_declarado: Option<Loc> = None;
        // T172: o usuário antes das rotas, que o recebem pelo tipo.
        let mut usuario: Option<ProvedorDeUsuario> = None;
        let mut usuario_declarado: Option<Loc> = None;
        for r in &declaracoes {
            for item in &r.itens {
                if let ItemDeRota::Usuario { loc, destino } = item
                    && let Some(p) = self.check_provedor_de_usuario(*loc, destino, program, &mut usuario_declarado)
                {
                    usuario = Some(p);
                }
            }
        }
        let tipo_do_usuario = usuario.as_ref().map(|u| u.tipo.clone());
        for r in &declaracoes {
            for item in &r.itens {
                if let ItemDeRota::Erro { loc, destino } = item
                    && let Some(p) = self.check_pagina_de_erro(*loc, r.tipo, destino, &paginas, program, &mut erro_declarado)
                {
                    pagina_de_erro = Some(p);
                }
            }
            let middlewares = self.resolve_middlewares(&r.middlewares, program, tipo_do_usuario.as_ref());
            let bloco = Bloco {
                tipo: r.tipo,
                prefixo: r.prefixo.clone(),
                middlewares,
                usuario: tipo_do_usuario.clone(),
                paginas: paginas.clone(),
                no_grupo: false,
            };
            self.check_itens(&r.itens, &bloco, program, &mut rotas);
        }
        self.confere_conflitos(&rotas);
        if let Some(u) = &mut usuario {
            u.entrar = self.rota_de_entrar(u.loc, &rotas);
        }
        let mut prefixos_api: Vec<String> = declaracoes
            .iter()
            .filter(|r| r.tipo == TipoDeRotas::Api)
            // A parte fixa, até o primeiro `{param}`: `/api/{versao}` → `/api`.
            .map(|r| r.prefixo.split('{').next().unwrap_or_default().trim_end_matches('/').to_string())
            .filter(|p| !p.is_empty())
            .collect();
        prefixos_api.sort();
        prefixos_api.dedup();
        Some(TypedTopLevel::Rotas {
            loc: primeira,
            rotas,
            pagina_de_erro,
            prefixos_api,
            usuario,
        })
    }

    /// `usuario -> f` (T172): uma vez só, com uma função que recebe a
    /// requisição e devolve o usuário, ou `nil` para quem não entrou.
    fn check_provedor_de_usuario(
        &mut self,
        loc: Loc,
        destino: &Referencia,
        program: &[TopLevel],
        declarado: &mut Option<Loc>,
    ) -> Option<ProvedorDeUsuario> {
        if let Some(antes) = *declarado {
            self.error(
                loc,
                format!(
                    "o programa já tem a função do usuário da linha {}: declare `usuario -> f` uma \
                     vez só.",
                    antes.line
                ),
            );
            return None;
        }
        *declarado = Some(loc);
        let funcao = self.resolve_funcao(destino, program, "o `usuario -> f`")?;
        let recebe = matches!(funcao.parametros.as_slice(), [(_, t)] if e_opaco_web(t, "Requisicao"));
        match funcao.retornos.as_slice() {
            [Type::Option { base }] if recebe && matches!(**base, Type::Record { .. }) => Some(ProvedorDeUsuario {
                loc,
                funcao: funcao.alvo,
                tipo: (**base).clone(),
                entrar: None,
            }),
            _ => {
                let tem = Type::Function {
                    params: funcao.parametros.iter().map(|(_, t)| t.clone()).collect(),
                    rettypes: funcao.retornos.clone(),
                };
                self.error(
                    destino.loc,
                    format!(
                        "a função do usuário '{destino}' recebe (req: web.Requisicao) e devolve o \
                         usuário que fez a requisição, ou `nil` (um `U?`, com U um record ou \
                         modelo); '{destino}' é {}.",
                        type_name(&tem)
                    ),
                );
                None
            }
        }
    }

    /// A rota para onde vai quem não entrou (T172): a `get` de `rotas web`,
    /// sem parâmetros no caminho, chamada `entrar` ou `modulo.entrar`.
    fn rota_de_entrar(&mut self, loc: Loc, rotas: &[RotaChecada]) -> Option<String> {
        let candidatas: Vec<&RotaChecada> = rotas
            .iter()
            .filter(|r| {
                r.tipo == TipoDeRotas::Web
                    && r.metodo == Metodo::Get
                    && (r.nome == "entrar" || r.nome.ends_with(".entrar"))
                    && parametros_do_caminho(&r.caminho).is_empty()
            })
            .collect();
        match candidatas.as_slice() {
            [] => None,
            [r] => Some(r.caminho.clone()),
            varias => {
                let quais: Vec<String> = varias.iter().map(|r| format!("{} ({})", r.nome, r.caminho)).collect();
                self.error(
                    loc,
                    format!(
                        "há mais de uma rota de entrar ({}): quem não entrou vai para a `get` \
                         chamada `entrar`, e ela precisa ser uma só.",
                        quais.join(" e ")
                    ),
                );
                None
            }
        }
    }

    /// T172, com os efeitos prontos: a função do usuário roda em toda rota
    /// que o recebe, inclusive nas `get`, e não pode escrever no banco.
    pub(super) fn confere_usuario(&mut self, programa: &TypedProgram) {
        let Some(u) = programa.iter().find_map(|top| match top {
            TypedTopLevel::Rotas { usuario: Some(u), .. } => Some(u.clone()),
            _ => None,
        }) else {
            return;
        };
        if self.efeitos_do_alvo(&u.funcao).escreve {
            self.error(
                u.loc,
                format!(
                    "a função do usuário '{}' escreve no banco: ela roda em toda rota que recebe o \
                     usuário, inclusive nas `get`. Grave no login, no controlador.",
                    u.funcao
                ),
            );
        }
    }

    /// `erro -> f` (T166): uma vez só, em `rotas web`, com uma função que
    /// recebe o status, a mensagem e o id da requisição e devolve um
    /// componente com `visao`.
    fn check_pagina_de_erro(
        &mut self,
        loc: Loc,
        tipo: TipoDeRotas,
        destino: &Referencia,
        paginas: &[String],
        program: &[TopLevel],
        declarado: &mut Option<Loc>,
    ) -> Option<PaginaDeErro> {
        if tipo == TipoDeRotas::Api {
            self.error(
                loc,
                "`erro -> f` só vale em `rotas web`: as `rotas api` respondem o erro em JSON, a \
                 quem quer que peça.",
            );
            return None;
        }
        if let Some(antes) = *declarado {
            self.error(
                loc,
                format!(
                    "o programa já tem a página de erro da linha {}: declare `erro -> f` uma vez só.",
                    antes.line
                ),
            );
            return None;
        }
        *declarado = Some(loc);
        let funcao = self.resolve_funcao(destino, program, "o gerador da página de erro")?;
        let recebe = matches!(
            funcao.parametros.as_slice(),
            [(_, Type::Integer), (_, Type::String), (_, Type::String)]
        );
        let render = match funcao.retornos.as_slice() {
            [t @ Type::Record { .. }] => self.render_de(t, paginas),
            _ => None,
        };
        match render {
            Some(render) if recebe => Some(PaginaDeErro { loc, funcao: funcao.alvo, render }),
            _ => {
                let tem = Type::Function {
                    params: funcao.parametros.iter().map(|(_, t)| t.clone()).collect(),
                    rettypes: funcao.retornos.clone(),
                };
                self.error(
                    destino.loc,
                    format!(
                        "a página de erro '{destino}' recebe (status: integer, mensagem: string, id: \
                         string) e devolve um componente com `visao`; '{destino}' é {}.",
                        type_name(&tem)
                    ),
                );
                None
            }
        }
    }

    /// T166, com os efeitos prontos: a página de erro responde também
    /// quando o banco, a sessão ou o estado falharam, por fora deles.
    pub(super) fn confere_pagina_de_erro(&mut self, programa: &TypedProgram) {
        let Some(p) = programa.iter().find_map(|top| match top {
            TypedTopLevel::Rotas { pagina_de_erro: Some(p), .. } => Some(p.clone()),
            _ => None,
        }) else {
            return;
        };
        let mut efeitos = self.efeitos_do_alvo(&p.funcao);
        let do_render = self.efeitos_do_alvo(&p.render);
        efeitos.assincrono |= do_render.assincrono;
        efeitos.estado |= do_render.estado;
        efeitos.sessao |= do_render.sessao;
        efeitos.le |= do_render.le;
        efeitos.escreve |= do_render.escreve;
        let mut usa = Vec::new();
        if efeitos.le || efeitos.escreve {
            usa.push("o banco");
        }
        if efeitos.sessao {
            usa.push("a sessão");
        }
        if efeitos.estado {
            usa.push("as variáveis do módulo");
        }
        if usa.is_empty() && efeitos.assincrono {
            usa.push("o que espera (tempo, rede)");
        }
        if !usa.is_empty() {
            self.error(
                p.loc,
                format!(
                    "a página de erro '{}' usa {}: ela responde também quando eles falharam, por \
                     fora da requisição. Monte a página só com o status, a mensagem e o id.",
                    p.funcao,
                    usa.join(", ")
                ),
            );
        }
    }

    fn check_itens(
        &mut self,
        itens: &[ItemDeRota],
        bloco: &Bloco,
        program: &[TopLevel],
        rotas: &mut Vec<RotaChecada>,
    ) {
        for item in itens {
            match item {
                ItemDeRota::Rota {
                    loc,
                    metodo,
                    caminho,
                    destino,
                    como_tela,
                    permite_escrita,
                } => {
                    let Some(funcao) = self.resolve_funcao(destino, program, "o controlador")
                    else {
                        continue;
                    };
                    let caminho = junta(&bloco.prefixo, caminho);
                    if let Some(mut rota) = self.check_rota(*loc, bloco, *metodo, caminho, funcao, None)
                    {
                        if *como_tela {
                            if !self.confere_tela(*loc, &rota) {
                                continue;
                            }
                            rota.tela = true;
                        }
                        rota.permite_escrita = *permite_escrita;
                        rotas.push(rota);
                    }
                }
                // T172: a do nível de cima já foi checada em `check_rotas`.
                ItemDeRota::Usuario { loc, .. } => {
                    if bloco.no_grupo {
                        self.error(
                            *loc,
                            "`usuario -> f` vale para o programa inteiro: declare-o direto em \
                             `rotas`, fora do `grupo`.",
                        );
                    }
                }
                // T182: o grafo já o trocou pelas rotas do módulo gerado. Aqui
                // só chega o de um arquivo visto sozinho (o editor).
                ItemDeRota::Admin { .. } => {}
                // T166: a do nível de cima já foi checada em `check_rotas`.
                ItemDeRota::Erro { loc, .. } => {
                    if bloco.no_grupo {
                        self.error(
                            *loc,
                            "`erro -> f` vale para o programa inteiro: declare-o direto em `rotas \
                             web`, fora do `grupo`.",
                        );
                    }
                }
                ItemDeRota::Grupo {
                    prefixo,
                    middlewares,
                    itens,
                    ..
                } => {
                    let mut dentro = bloco.clone();
                    dentro.no_grupo = true;
                    dentro.prefixo = junta(&bloco.prefixo, prefixo);
                    let usuario = dentro.usuario.clone();
                    dentro
                        .middlewares
                        .extend(self.resolve_middlewares(middlewares, program, usuario.as_ref()));
                    self.check_itens(itens, &dentro, program, rotas);
                }
                ItemDeRota::Recurso {
                    loc,
                    caminho,
                    modulo,
                    modulo_loc,
                    filtro,
                } => self.check_recurso(
                    *loc,
                    bloco,
                    &junta(&bloco.prefixo, caminho),
                    modulo,
                    *modulo_loc,
                    filtro.as_ref(),
                    program,
                    rotas,
                ),
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn check_recurso(
        &mut self,
        loc: Loc,
        bloco: &Bloco,
        caminho: &str,
        modulo: &str,
        modulo_loc: Loc,
        filtro: Option<&FiltroDeAcoes>,
        program: &[TopLevel],
        rotas: &mut Vec<RotaChecada>,
    ) {
        let existentes: Vec<&str> = ACOES
            .iter()
            .filter(|(_, _, _, so_web)| !so_web || bloco.tipo == TipoDeRotas::Web)
            .map(|(nome, ..)| *nome)
            .collect();
        let filtradas = match filtro {
            Some(FiltroDeAcoes::Apenas(a) | FiltroDeAcoes::Exceto(a)) => a.as_slice(),
            None => &[],
        };
        let mut invalida = false;
        for (acao, acao_loc) in filtradas {
            if existentes.contains(&acao.as_str()) {
                continue;
            }
            invalida = true;
            if ACOES.iter().any(|(nome, ..)| nome == acao) {
                self.error(
                    *acao_loc,
                    format!(
                        "a ação '{acao}' é de formulário e só existe em `rotas web`; em `rotas \
                         api` um recurso tem {}.",
                        existentes.join(", ")
                    ),
                );
            } else {
                self.error(
                    *acao_loc,
                    format!(
                        "'{acao}' não é uma ação de recurso; as ações são {}.",
                        existentes.join(", ")
                    ),
                );
            }
        }
        if invalida {
            return;
        }
        // O módulo, uma vez só: sem ele, nenhuma ação resolve, e o mesmo
        // erro sairia uma vez por ação.
        if !matches!(self.modules.get(modulo), Some(ModuleRef::Usuario(_))) {
            let primeira = Referencia {
                loc: modulo_loc,
                modulo: Some(modulo.to_string()),
                nome: "lista".to_string(),
            };
            let _ = self.resolve_funcao(&primeira, program, PAPEL_DE_RECURSO);
            return;
        }
        let incluida = |acao: &str| match filtro {
            None => true,
            Some(FiltroDeAcoes::Apenas(a)) => a.iter().any(|(n, _)| n == acao),
            Some(FiltroDeAcoes::Exceto(a)) => !a.iter().any(|(n, _)| n == acao),
        };
        for (acao, metodo, sufixo, _) in ACOES {
            if !existentes.contains(&acao) || !incluida(acao) {
                continue;
            }
            let referencia = Referencia {
                loc: modulo_loc,
                modulo: Some(modulo.to_string()),
                nome: acao.to_string(),
            };
            let Some(funcao) = self.resolve_acao(&referencia, caminho, loc) else {
                continue;
            };
            let caminho = format!("{}{sufixo}", if caminho == "/" { "" } else { caminho });
            let caminho = if caminho.is_empty() { "/".to_string() } else { caminho };
            if let Some(rota) =
                self.check_rota(loc, bloco, metodo, caminho, funcao, Some(acao.to_string()))
            {
                rotas.push(rota);
            }
        }
    }

    /// A função de uma ação de recurso, com o erro que diz como tirar a
    /// ação quando ela não existe.
    fn resolve_acao(&mut self, referencia: &Referencia, caminho: &str, loc: Loc) -> Option<Funcao> {
        let modulo = referencia.modulo.as_deref().unwrap_or_default();
        let real = match self.modules.get(modulo) {
            Some(ModuleRef::Usuario(real)) => real.clone(),
            _ => return None,
        };
        let existe = self
            .exports
            .get(&real)
            .is_some_and(|m| m.funcs.contains_key(&referencia.nome));
        if !existe {
            let acao = &referencia.nome;
            self.error(
                loc,
                format!(
                    "o recurso '{caminho}' precisa da função '{modulo}.{acao}' (a ação \
                     '{acao}'); declare-a em '{real}', ou tire a ação com `exceto {acao}`."
                ),
            );
            return None;
        }
        self.resolve_funcao(referencia, &[], PAPEL_DE_RECURSO)
    }

    /// Os middlewares de um `com`. Cada um recebe, se precisar, a
    /// `web.Requisicao` e, com `usuario -> f` (T172), o usuário (`U` ou
    /// `U?`), em qualquer ordem, cada um uma vez; devolve `web.Resposta?`.
    /// O que só olha o usuário (`exige_admin(u: Usuario)`, T174) não precisa
    /// da requisição.
    fn resolve_middlewares(
        &mut self,
        referencias: &[Referencia],
        program: &[TopLevel],
        usuario: Option<&Type>,
    ) -> Vec<Middleware> {
        let mut alvos = Vec::new();
        for r in referencias {
            let Some(funcao) = self.resolve_funcao(r, program, "o middleware") else {
                continue;
            };
            let args: Option<Vec<ArgDeMiddleware>> = funcao
                .parametros
                .iter()
                .map(|(_, t)| {
                    if e_opaco_web(t, "Requisicao") {
                        Some(ArgDeMiddleware::Requisicao)
                    } else {
                        do_usuario(t, usuario)
                    }
                })
                .collect();
            let args = args.filter(|a| {
                let conta = |x: ArgDeMiddleware| a.iter().filter(|y| **y == x).count();
                conta(ArgDeMiddleware::Requisicao) <= 1
                    && conta(ArgDeMiddleware::Usuario) + conta(ArgDeMiddleware::UsuarioOpcional) <= 1
            });
            let resposta = matches!(funcao.retornos.as_slice(),
                [Type::Option { base }] if e_opaco_web(base, "Resposta"));
            match args {
                Some(args) if resposta => alvos.push(Middleware { alvo: funcao.alvo, args }),
                _ => {
                    let tipos: Vec<String> = funcao.parametros.iter().map(|(_, t)| type_name(t)).collect();
                    let rets: Vec<String> = funcao.retornos.iter().map(type_name).collect();
                    let tem = format!(
                        "({}): {}",
                        tipos.join(", "),
                        if rets.is_empty() { "nada".to_string() } else { rets.join(", ") }
                    );
                    let mensagem = match usuario {
                        None => format!(
                            "o middleware '{r}' precisa ter a assinatura (web.Requisicao): \
                             web.Resposta? (a requisição pode faltar, se ele não a usa) — \
                             devolve `nil` para seguir, ou a resposta que interrompe a \
                             requisição; a dele é {tem}."
                        ),
                        Some(u) => format!(
                            "o middleware '{r}' recebe, se precisar, a web.Requisicao e o \
                             usuário ({u} ou {u}?), cada um uma vez, e devolve web.Resposta? — \
                             `nil` para seguir, ou a resposta que interrompe a requisição; a \
                             dele é {tem}.",
                            u = type_name(u)
                        ),
                    };
                    self.error(r.loc, mensagem);
                }
            }
        }
        alvos
    }

    /// Resolve `modulo.funcao` ou `funcao` a uma função Titan, com os nomes
    /// dos parâmetros. `papel` entra na mensagem de erro.
    /// A função que desenha o componente que um controlador devolve (`X`
    /// ou `X?`), se `X` for um componente com `visao` (T137): do módulo
    /// principal ou de um módulo importado.
    fn render_de(&self, ty: &Type, paginas: &[String]) -> Option<Alvo> {
        let ty = match ty {
            Type::Option { base } => base.as_ref(),
            t => t,
        };
        let Type::Record { name, .. } = ty else {
            return None;
        };
        let nome = crate::ast::Componente::nome_do_render(name);
        if paginas.contains(name) {
            return Some(Alvo { modulo: None, nome });
        }
        let mut modulos: Vec<&String> = self.exports.keys().collect();
        modulos.sort();
        modulos.into_iter().find_map(|real| {
            let m = &self.exports[real];
            (m.records.contains_key(name) && m.funcs.contains_key(&nome))
                .then(|| Alvo { modulo: Some(real.clone()), nome: nome.clone() })
        })
    }

    pub(super) fn resolve_funcao(&mut self, r: &Referencia, program: &[TopLevel], papel: &str) -> Option<Funcao> {
        let (de_que, declarado) =
            if papel == PAPEL_DE_TAREFA { ("", "declarada") } else { (" de uma rota", "declarado") };
        let Some(modulo) = &r.modulo else {
            // Função do módulo principal.
            let declarada = program.iter().find_map(|n| match n {
                TopLevel::TopLevelFunc {
                    name,
                    params,
                    islocal,
                    ..
                } if *name == r.nome => Some((params, *islocal)),
                _ => None,
            });
            // O servidor gerado mora num `mod` à parte: uma `local function`
            // do módulo principal não é visível de lá.
            if let Some((_, true)) = declarada {
                self.error(
                    r.loc,
                    format!(
                        "'{}' é `local` e não pode ser {papel}{de_que}; tire o `local`.",
                        r.nome
                    ),
                );
                return None;
            }
            let declarada = declarada.map(|(params, _)| params);
            let simbolo = self.st.find_symbol(&r.nome).cloned();
            return match (declarada, simbolo) {
                (
                    Some(params),
                    Some(Symbol {
                        ty: Type::Function { params: tipos, rettypes },
                        def_loc,
                        ..
                    }),
                ) => {
                    let assinatura = Type::Function { params: tipos.clone(), rettypes: rettypes.clone() };
                    self.record_use(r.loc, def_loc, &r.nome, &assinatura);
                    Some(Funcao {
                        alvo: Alvo {
                            modulo: None,
                            nome: r.nome.clone(),
                        },
                        escrito: None,
                        parametros: params.iter().map(|p| p.name.clone()).zip(tipos).collect(),
                        retornos: rettypes,
                    })
                }
                // Declarada, mas a assinatura não resolveu: o erro já saiu.
                (Some(_), _) => None,
                (None, _) => {
                    self.error(
                        r.loc,
                        format!(
                            "{papel} '{}' não foi {declarado}: escreva `modulo.funcao` para uma \
                             função de outro módulo, ou declare `function {}` neste arquivo.",
                            r.nome, r.nome
                        ),
                    );
                    None
                }
            };
        };
        let real = match self.modules.get(modulo) {
            // Há um `import` com esse nome, mas ele falhou: o erro já saiu
            // nele, e repeti-lo em cada rota só esconderia a causa.
            None if program.iter().any(|n| matches!(n,
                TopLevel::TopLevelImport { localname, .. } if localname == modulo)) =>
            {
                return None;
            }
            None => {
                self.error(
                    r.loc,
                    format!(
                        "o módulo '{modulo}' de '{r}' não foi importado: acrescente \
                         `import {modulo}` no começo do arquivo."
                    ),
                );
                return None;
            }
            Some(ModuleRef::Capability(_)) => {
                self.error(
                    r.loc,
                    format!(
                        "'{r}' é da capability '{modulo}'; {papel}{de_que} é uma função \
                         Titan do programa."
                    ),
                );
                return None;
            }
            Some(ModuleRef::Usuario(real)) => real.clone(),
        };
        let exportado = self.exports.get(&real)?;
        let (Some(Type::Function { params, rettypes }), Some(nomes)) = (
            exportado.funcs.get(&r.nome).cloned(),
            exportado.parametros.get(&r.nome).cloned(),
        ) else {
            let mensagem = if exportado.locais.contains(&r.nome) {
                format!(
                    "'{r}' é `local` em '{real}' e não pode ser {papel}{de_que}; tire o \
                     `local`."
                )
            } else {
                format!("o módulo '{real}' não tem a função '{}'.", r.nome)
            };
            self.error(r.loc, mensagem);
            return None;
        };
        self.usa_modulo(r.loc, modulo);
        // O `recurso "/x" -> modulo` só escreve o módulo.
        if papel != PAPEL_DE_RECURSO {
            let assinatura = Type::Function { params: params.clone(), rettypes: rettypes.clone() };
            self.usa_de_fora(super::depois_do_ponto(r.loc, modulo), &real, &r.nome, &assinatura);
        }
        Some(Funcao {
            alvo: Alvo {
                modulo: Some(real),
                nome: r.nome.clone(),
            },
            escrito: Some(modulo.to_string()),
            parametros: nomes.into_iter().zip(params).collect(),
            retornos: rettypes,
        })
    }

    fn check_rota(
        &mut self,
        loc: Loc,
        bloco: &Bloco,
        metodo: Metodo,
        caminho: String,
        funcao: Funcao,
        acao: Option<String>,
    ) -> Option<RotaChecada> {
        let nome = funcao.alvo.to_string();
        let mut do_caminho = parametros_do_caminho(&caminho);
        let mut ok = true;
        let mut parametros = Vec::new();
        let mut requisicao = false;
        let mut record: Option<String> = None;
        let mut envio = false;
        for (p, ty) in &funcao.parametros {
            let origem = if let Some(i) = do_caminho.iter().position(|c| c == p) {
                do_caminho.remove(i);
                if !matches!(ty, Type::Integer | Type::String) {
                    self.error(
                        loc,
                        format!(
                            "o parâmetro '{p}' de '{nome}' vem do caminho ('{{{p}}}') e precisa \
                             ser integer ou string, não {}.",
                            type_name(ty)
                        ),
                    );
                    ok = false;
                }
                Origem::Caminho
            } else if let Some(arg) = do_usuario(ty, bloco.usuario.as_ref()) {
                // T172: quem fez a requisição.
                if arg == ArgDeMiddleware::Usuario {
                    Origem::Usuario
                } else {
                    Origem::UsuarioOpcional
                }
            } else if e_opaco_web(ty, "Requisicao") {
                if requisicao {
                    self.error(
                        loc,
                        format!("'{nome}' recebe a web.Requisicao duas vezes ('{p}')."),
                    );
                    ok = false;
                }
                requisicao = true;
                Origem::Requisicao
            } else if let Type::Record { name: record_nome, .. } = ty {
                // T148: um modelo não vem da requisição.
                if let Some(motivo) = self.motivo_modelo_de_fora(ty) {
                    // T172: o modelo do usuário vem de `usuario -> f`.
                    let dica = if bloco.usuario.is_none() {
                        "; se é quem fez a requisição, declare `usuario -> f` em `rotas`"
                    } else {
                        ""
                    };
                    self.error(loc, format!("o parâmetro '{p}' de '{nome}' é {record_nome}: {motivo}{dica}."));
                    ok = false;
                }
                if let Some(outro) = &record {
                    self.error(
                        loc,
                        format!(
                            "'{nome}' recebe dois records ('{outro}' e '{p}'); a requisição tem \
                             um corpo só: junte os dados num record."
                        ),
                    );
                    ok = false;
                }
                record = Some(p.clone());
                if metodo.tem_corpo() && self.tem_arquivo(ty) {
                    // T175: o record vem de `multipart/form-data`, com os
                    // campos que um formulário manda.
                    envio = true;
                    if let Some((campo, t)) = self.campo_fora_do_envio(ty) {
                        self.error(
                            loc,
                            format!(
                                "o parâmetro '{p}' de '{nome}' tem arquivo e vem em \
                                 multipart/form-data, que leva escalares, enums sem dados, \
                                 web.Arquivo, e `T?` ou lista deles: o campo '{campo}' de \
                                 {record_nome} é {}.",
                                type_name(&t)
                            ),
                        );
                        ok = false;
                    }
                    Origem::Corpo
                } else if metodo.tem_corpo() {
                    if let Some(motivo) = self.motivo_sem_json(ty) {
                        self.error(
                            loc,
                            format!(
                                "o parâmetro '{p}' de '{nome}' vem do corpo JSON, mas \
                                 {record_nome} não tem forma JSON: {motivo}."
                            ),
                        );
                        ok = false;
                    }
                    Origem::Corpo
                } else {
                    let campos = match self.tipo_nominal_completo(record_nome) {
                        Some(Type::Record { fields, .. }) => fields,
                        _ => Vec::new(),
                    };
                    if let Some((campo, t)) = campos.iter().find(|(_, t)| !self.cabe_na_query(t)) {
                        self.error(
                            loc,
                            format!(
                                "o parâmetro '{p}' de '{nome}' vem da query (`{}` não tem \
                                 corpo), e a query só traz escalares e enums sem dados: o campo '{campo}' de \
                                 {record_nome} é {}.",
                                metodo.palavra(),
                                type_name(t)
                            ),
                        );
                        ok = false;
                    }
                    Origem::QueryRecord
                }
            } else if self.cabe_na_query(ty) {
                Origem::Query
            } else if crate::regras::campo_de_arquivo(ty) {
                self.error(
                    loc,
                    format!(
                        "o parâmetro '{p}' de '{nome}' é {}, e um arquivo vem num campo do record \
                         do corpo: declare um record com o campo '{p}: {}' e receba o record.",
                        type_name(ty),
                        type_name(ty)
                    ),
                );
                ok = false;
                Origem::Query
            } else {
                self.error(
                    loc,
                    format!(
                        "o parâmetro '{p}' de '{nome}' é {} e não tem de onde vir: do caminho \
                         vêm integer e string, da query os escalares, os enums sem dados e `T?`, do corpo um \
                         record, e web.Requisicao é a requisição inteira.",
                        type_name(ty)
                    ),
                );
                ok = false;
                Origem::Query
            };
            parametros.push(ParametroDeRota {
                nome: p.clone(),
                ty: ty.clone(),
                origem,
            });
        }
        for faltando in &do_caminho {
            self.error(
                loc,
                format!(
                    "o caminho '{caminho}' tem '{{{faltando}}}', mas '{nome}' não tem um \
                     parâmetro '{faltando}'."
                ),
            );
            ok = false;
        }
        let retorno = match funcao.retornos.as_slice() {
            [] | [Type::Nil] => RetornoDeRota::Nada,
            [t] if e_opaco_web(t, "Resposta") => RetornoDeRota::Resposta,
            [Type::Option { base }] if e_opaco_web(base, "Resposta") => RetornoDeRota::RespostaOpcional,
            [Type::String] if bloco.tipo == TipoDeRotas::Web => RetornoDeRota::Html,
            [t] if bloco.tipo == TipoDeRotas::Web && self.render_de(t, &bloco.paginas).is_some() => {
                let (tipo, opcional) = match t {
                    Type::Option { base } => ((**base).clone(), true),
                    t => (t.clone(), false),
                };
                let render = self.render_de(t, &bloco.paginas).expect("conferido no guarda");
                RetornoDeRota::Componente { tipo, render, opcional }
            }
            [t] => match self.motivo_sem_json(t) {
                Some(motivo) => {
                    self.error(
                        loc,
                        format!(
                            "'{nome}' devolve {}, que não vira resposta: {motivo}. Devolva um \
                             valor com forma JSON ou uma web.Resposta.",
                            type_name(t)
                        ),
                    );
                    ok = false;
                    RetornoDeRota::Nada
                }
                None => match t {
                    Type::Option { base } => RetornoDeRota::Opcional((**base).clone()),
                    t => RetornoDeRota::Json(t.clone()),
                },
            },
            _ => {
                self.error(
                    loc,
                    format!(
                        "'{nome}' devolve {} valores; um controlador devolve um só (ou nenhum).",
                        funcao.retornos.len()
                    ),
                );
                ok = false;
                RetornoDeRota::Nada
            }
        };
        let nome_da_rota = match &acao {
            Some(a) => format!("{}.{a}", funcao.escrito.as_deref().unwrap_or_default()),
            None => match &funcao.escrito {
                Some(m) => format!("{m}.{}", funcao.alvo.nome),
                None => funcao.alvo.nome.clone(),
            },
        };
        // T172: a rota exige o usuário se alguém nela o recebe sem `?`.
        let args_dos_middlewares = bloco.middlewares.iter().flat_map(|m| m.args.iter().copied());
        let origens = parametros.iter().map(|p| match p.origem {
            Origem::Usuario => ArgDeMiddleware::Usuario,
            Origem::UsuarioOpcional => ArgDeMiddleware::UsuarioOpcional,
            _ => ArgDeMiddleware::Requisicao,
        });
        let todos: Vec<ArgDeMiddleware> = args_dos_middlewares.chain(origens).collect();
        let usuario = if todos.contains(&ArgDeMiddleware::Usuario) {
            UsoDoUsuario::Exigido
        } else if todos.contains(&ArgDeMiddleware::UsuarioOpcional) {
            UsoDoUsuario::Opcional
        } else {
            UsoDoUsuario::Nenhum
        };
        ok.then(|| RotaChecada {
            loc,
            tipo: bloco.tipo,
            metodo,
            caminho,
            middlewares: bloco.middlewares.clone(),
            usuario,
            envio,
            controlador: funcao.alvo,
            parametros,
            retorno,
            nome: nome_da_rota,
            acao,
            tela: false,
            permite_escrita: false,
            escreve: false,
        })
    }

    /// O record tem um campo `web.Arquivo`, `web.Arquivo?` ou
    /// `{web.Arquivo}` (T175).
    fn tem_arquivo(&self, ty: &Type) -> bool {
        let Type::Record { name, fields } = ty else {
            return false;
        };
        self.campos_do_record(name, fields).iter().any(|(_, t)| crate::regras::campo_de_arquivo(t))
    }

    /// O primeiro campo que não cabe num `multipart/form-data` (T175).
    fn campo_fora_do_envio(&self, ty: &Type) -> Option<(String, Type)> {
        let Type::Record { name, fields } = ty else {
            return None;
        };
        let cabe = |t: &Type| e_escalar(t) || self.enum_sem_dados(t);
        self.campos_do_record(name, fields).into_iter().find(|(_, t)| {
            !(crate::regras::campo_de_arquivo(t)
                || match t {
                    Type::Option { base } | Type::Array { elem: base } => cabe(base),
                    t => cabe(t),
                })
        })
    }

    /// Um enum que é só o nome da variante: cabe num campo de texto.
    fn enum_sem_dados(&self, ty: &Type) -> bool {
        let Type::Sum { name, variants } = ty else {
            return false;
        };
        let completo = self.tipo_nominal_completo(name);
        let variantes = match &completo {
            Some(Type::Sum { variants, .. }) => variants,
            _ => variants,
        };
        variantes.iter().all(|(_, dados)| dados.is_empty())
    }

    /// O que vem na query: um escalar, um enum sem dados (T182), ou o
    /// opcional de um deles.
    fn cabe_na_query(&self, ty: &Type) -> bool {
        let base = match ty {
            Type::Option { base } => base.as_ref(),
            t => t,
        };
        e_escalar(base) || self.enum_sem_dados(base)
    }

    /// Os efeitos de uma função nomeada por uma rota.
    pub(super) fn efeitos_do_alvo(&self, alvo: &Alvo) -> Efeitos {
        match &alvo.modulo {
            None => self.efeitos_funcs.get(&alvo.nome).copied(),
            Some(m) => self.exports.get(m).and_then(|e| e.efeitos.get(&alvo.nome).copied()),
        }
        .unwrap_or_default()
    }

    /// T152, com os efeitos prontos: marca as rotas que escrevem no banco
    /// e recusa o `get` que escreve sem `permite escrita` (CSRF por GET, a
    /// pré-busca do navegador que muda dados), e o `permite escrita` que
    /// não permite nada.
    pub(super) fn confere_escritas(&mut self, programa: &mut TypedProgram) {
        let mut erros = Vec::new();
        for top in programa.iter_mut() {
            let TypedTopLevel::Rotas { rotas, .. } = top else {
                continue;
            };
            for rota in rotas.iter_mut() {
                let quem = std::iter::once(&rota.controlador)
                    .chain(rota.middlewares.iter().map(|m| &m.alvo))
                    .find(|a| self.efeitos_do_alvo(a).escreve)
                    .cloned();
                rota.escreve = quem.is_some();
                let rotulo = format!("`{} {:?}`", rota.metodo.palavra(), rota.caminho);
                match (rota.metodo == Metodo::Get, quem, rota.permite_escrita) {
                    (true, Some(quem), false) => {
                        let papel = if quem == rota.controlador { "o controlador" } else { "o middleware" };
                        let saida = match &rota.acao {
                            Some(acao) => format!(
                                "A ação '{acao}' de um `recurso` é um GET: declare a rota à parte, com \
                                 `permite escrita` depois do controlador, se for mesmo preciso."
                            ),
                            None => "Use post, put, patch ou delete; se for mesmo preciso, escreva \
                                     `permite escrita` depois do controlador."
                                .to_string(),
                        };
                        erros.push((
                            rota.loc,
                            format!(
                                "a rota {rotulo} chama {papel} '{quem}', que escreve no banco: um GET \
                                 não muda dados (o navegador pode pré-buscá-lo, e um link basta para \
                                 dispará-lo). {saida}"
                            ),
                        ));
                    }
                    (false, _, true) => erros.push((
                        rota.loc,
                        format!(
                            "`permite escrita` só vale num `get`: a rota {rotulo} já pode escrever."
                        ),
                    )),
                    (true, None, true) => erros.push((
                        rota.loc,
                        format!(
                            "a rota {rotulo} tem `permite escrita`, mas nem '{}' nem os middlewares \
                             dela escrevem no banco: tire o `permite escrita`.",
                            rota.controlador
                        ),
                    )),
                    _ => {}
                }
            }
        }
        for (loc, mensagem) in erros {
            self.error(loc, mensagem);
        }
    }

    /// `como tela` (T139): só em `get` de `rotas web`, e só com um
    /// controlador que devolve um componente cujas props viram JSON (é
    /// assim que elas chegam ao navegador).
    fn confere_tela(&mut self, loc: Loc, rota: &RotaChecada) -> bool {
        let motivo = if rota.tipo != TipoDeRotas::Web {
            Some("`como tela` só vale em `rotas web`: uma tela é uma página, e `rotas api` respondem JSON.".to_string())
        } else if rota.metodo != Metodo::Get {
            Some(format!(
                "`como tela` só vale em `get`: uma tela é uma página que se abre, e esta rota é `{}`.",
                rota.metodo.palavra()
            ))
        } else {
            match &rota.retorno {
                RetornoDeRota::Componente { tipo, .. } => self.motivo_sem_json(tipo).map(|motivo| {
                    format!(
                        "as props de '{}' vão ao navegador em JSON para montar a tela, e {motivo}.",
                        type_name(tipo)
                    )
                }),
                _ => Some(format!(
                    "`como tela` precisa de um controlador que devolva um componente com `visao`; \
                     '{}' não devolve.",
                    rota.controlador
                )),
            }
        };
        match motivo {
            Some(m) => {
                self.error(loc, m);
                false
            }
            None => true,
        }
    }

    /// Rotas repetidas, caminhos que o roteador não distingue e caminhos
    /// reservados.
    fn confere_conflitos(&mut self, rotas: &[RotaChecada]) {
        let mut vistas: HashMap<(Metodo, String), &RotaChecada> = HashMap::new();
        let mut nomes_por_forma: HashMap<String, &RotaChecada> = HashMap::new();
        for rota in rotas {
            let do_titan = rota.caminho.strip_prefix(DO_TITAN).is_some_and(|r| r.is_empty() || r.starts_with('/'));
            if do_titan || RESERVADOS.contains(&rota.caminho.as_str()) || rota.caminho.starts_with("/docs/") {
                self.error(
                    rota.loc,
                    format!(
                        "o caminho '{}' é do servidor gerado ({}); escolha outro.",
                        rota.caminho,
                        match rota.caminho.as_str() {
                            "/openapi.json" => "o documento OpenAPI",
                            _ if do_titan => "os arquivos do cliente e a saúde do processo",
                            _ => "a documentação da API",
                        }
                    ),
                );
                continue;
            }
            let f = forma(&rota.caminho);
            if let Some(outra) = vistas.get(&(rota.metodo, f.clone())) {
                let mensagem = if outra.caminho == rota.caminho {
                    format!(
                        "a rota {} {} já foi declarada na linha {}.",
                        rota.metodo.http(),
                        rota.caminho,
                        outra.loc.line
                    )
                } else {
                    format!(
                        "a rota {} {} é a mesma que {} {} (linha {}): só o nome do \
                         parâmetro muda.",
                        rota.metodo.http(),
                        rota.caminho,
                        outra.metodo.http(),
                        outra.caminho,
                        outra.loc.line
                    )
                };
                self.error(rota.loc, mensagem);
                continue;
            }
            vistas.insert((rota.metodo, f.clone()), rota);
            match nomes_por_forma.get(&f) {
                Some(outra) if outra.caminho != rota.caminho => self.error(
                    rota.loc,
                    format!(
                        "'{}' e '{}' (linha {}) diferem só no nome dos parâmetros; use os \
                         mesmos nomes, porque o roteador não distingue os dois.",
                        rota.caminho, outra.caminho, outra.loc.line
                    ),
                ),
                Some(_) => {}
                None => {
                    nomes_por_forma.insert(f, rota);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;
    use crate::parser::parse;

    const TAREFAS: &str = r#"
import web

record Tarefa
    id: integer
    titulo: string  tamanho 1..120
    feita: boolean
end

record NovaTarefa
    titulo: string  tamanho 1..120
end

record Filtro
    feita: boolean?
    pagina: integer?
end

record ComLista
    tags: {string}
end

function lista(filtro: Filtro): {Tarefa}
    return {}
end

function mostra(id: integer): Tarefa?
    return nil
end

function cria(nova: NovaTarefa): Tarefa
    return {id = 1, titulo = nova.titulo, feita = false}
end

function atualiza(id: integer, dados: NovaTarefa): Tarefa?
    return nil
end

function remove(id: integer)
end

function busca(q: string, limite: integer?, req: web.Requisicao): web.Resposta
    return web.texto(q)
end

function por_lista(filtro: ComLista): integer
    return #filtro.tags
end

function nota(id: float): integer
    return 0
end

function devolve_requisicao(req: web.Requisicao): web.Requisicao
    return req
end

function dois(a: NovaTarefa, b: NovaTarefa): integer
    return 0
end

function lista_de_numeros(xs: {integer}): integer
    return 0
end

local function interna(): integer
    return 0
end
"#;

    const AUTH: &str = r#"
import web

function token(req: web.Requisicao): web.Resposta?
    if req.cabecalho("authorization") == nil then
        return web.status(401)
    end
    return nil
end

function registra(req: web.Requisicao): web.Resposta?
    return nil
end

function errado(x: integer): integer
    return x
end
"#;

    fn programa(fonte: &str) -> Program {
        let tokens = lex(fonte).unwrap_or_else(|e| panic!("erro léxico: {e}"));
        parse(&tokens).unwrap_or_else(|e| panic!("erro sintático: {e}"))
    }

    fn exports() -> Exportacoes {
        let mut exports = Exportacoes::new();
        for (nome, fonte) in [("tarefas", TAREFAS), ("auth", AUTH)] {
            let (_, exportado) = check_com(&programa(fonte), Contexto::importado(exports.clone()))
                .unwrap_or_else(|e| panic!("'{nome}' não compila: {e:?}"));
            exports.insert(nome.to_string(), exportado);
        }
        exports
    }

    fn checa(principal: &str) -> Result<Vec<RotaChecada>, String> {
        let fonte = format!("import tarefas\nimport auth\nimport web\n{principal}");
        match check_com(&programa(&fonte), Contexto::principal(exports())) {
            Ok((checado, _)) => Ok(checado
                .program
                .into_iter()
                .find_map(|t| match t {
                    TypedTopLevel::Rotas { rotas, .. } => Some(rotas),
                    _ => None,
                })
                .expect("programa com rotas")),
            Err(erros) => Err(erros.iter().map(|e| format!("{}: {}", e.loc.line, e.message)).collect::<Vec<_>>().join("\n")),
        }
    }

    fn erro(principal: &str) -> String {
        checa(principal).expect_err(principal)
    }

    #[test]
    fn t137_componente_com_visao_vira_pagina_em_rotas_web() {
        let rotas = checa(
            "componente Pagina\n    prop n: integer\n    visao \"p.html\"\nend\n\
             componente SemVisao\n    prop n: integer\nend\n\
             function p(): Pagina\n    return {n = 1}\nend\n\
             function q(n: integer): Pagina?\n    return nil\nend\n\
             function r(): SemVisao\n    return {n = 1}\nend\n\
             rotas web\n    get \"/p\" -> p\n    get \"/q/{n}\" -> q\n    get \"/r\" -> r\nend\n\
             rotas api\n    get \"/api/p\" -> p\nend\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let render = Alvo { modulo: None, nome: "titan_render_pagina".to_string() };
        assert!(matches!(&rotas[0].retorno,
            RetornoDeRota::Componente { render: r, opcional: false, .. } if *r == render));
        assert!(matches!(&rotas[1].retorno,
            RetornoDeRota::Componente { render: r, opcional: true, .. } if *r == render));
        // Sem `visao` não há como desenhar: o record vai como JSON. Numa
        // rota `api`, o componente também é JSON (as props).
        assert!(matches!(&rotas[2].retorno, RetornoDeRota::Json(_)));
        assert!(matches!(&rotas[3].retorno, RetornoDeRota::Json(Type::Record { name, .. }) if name == "Pagina"));
    }

    #[test]
    fn t166_pagina_de_erro() {
        let base = "modelo Nota\n    texto: string\nend\n\
                    componente Falhou\n    prop status: integer\n    prop mensagem: string\n    prop id: string\n    visao \"e.html\"\nend\n\
                    componente Bruto\n    prop status: integer\nend\n\
                    function p(): Falhou\n    return {status = 200, mensagem = \"\", id = \"\"}\nend\n\
                    function falhou(status: integer, mensagem: string, id: string): Falhou\n    return {status = status, mensagem = mensagem, id = id}\nend\n\
                    function poucos(status: integer): Falhou\n    return {status = status, mensagem = \"\", id = \"\"}\nend\n\
                    function bruto(status: integer, mensagem: string, id: string): Bruto\n    return {status = status}\nend\n\
                    function talvez(status: integer, mensagem: string, id: string): Falhou?\n    return nil\nend\n\
                    function conta(status: integer, mensagem: string, id: string): Falhou\n    return {status = Nota.contar(), mensagem = mensagem, id = id}\nend\n";
        let fonte = format!("import tarefas\nimport auth\nimport web\n{base}rotas web\n    erro -> falhou\n    get \"/p\" -> p\nend\n");
        let (checado, _) = check_com(&programa(&fonte), Contexto::principal(exports())).unwrap_or_else(|e| panic!("{e:?}"));
        let pagina = checado.program.iter().find_map(|t| match t {
            TypedTopLevel::Rotas { pagina_de_erro, .. } => pagina_de_erro.clone(),
            _ => None,
        });
        let pagina = pagina.expect("a página de erro");
        assert_eq!((pagina.funcao.to_string(), pagina.render.nome.as_str()), ("falhou".to_string(), "titan_render_falhou"));
        // As rotas começam na linha 4 + 30 da base = 34.
        for (rotas, esperado) in [
            ("rotas api\n    erro -> falhou\n    get \"/a\" -> p\nend", "35: `erro -> f` só vale em `rotas web`"),
            (
                "rotas web\n    grupo \"/g\"\n        erro -> falhou\n        get \"/a\" -> p\n    end\nend",
                "36: `erro -> f` vale para o programa inteiro: declare-o direto em `rotas web`, fora do `grupo`.",
            ),
            (
                "rotas web\n    erro -> falhou\n    get \"/a\" -> p\nend\nrotas web\n    erro -> falhou\n    get \"/b\" -> p\nend",
                "39: o programa já tem a página de erro da linha 35: declare `erro -> f` uma vez só.",
            ),
            (
                "rotas web\n    erro -> poucos\n    get \"/a\" -> p\nend",
                "35: a página de erro 'poucos' recebe (status: integer, mensagem: string, id: string) e devolve um componente com `visao`; 'poucos' é ",
            ),
            ("rotas web\n    erro -> bruto\n    get \"/a\" -> p\nend", "a página de erro 'bruto' recebe"),
            ("rotas web\n    erro -> talvez\n    get \"/a\" -> p\nend", "a página de erro 'talvez' recebe"),
            ("rotas web\n    erro -> nada\n    get \"/a\" -> p\nend", "o gerador da página de erro 'nada' não foi declarado"),
            ("rotas web\n    erro -> tarefas.cria\n    get \"/a\" -> p\nend", "a página de erro 'tarefas.cria' recebe"),
            (
                "rotas web\n    erro -> conta\n    get \"/a\" -> p\nend",
                "35: a página de erro 'conta' usa o banco: ela responde também quando eles falharam, por fora \
                 da requisição. Monte a página só com o status, a mensagem e o id.",
            ),
        ] {
            let e = erro(&format!("{base}{rotas}\n"));
            assert!(e.contains(esperado), "{rotas}\n→ {e}");
        }
    }

    /// T174: o middleware que só olha o usuário não precisa da requisição,
    /// e o que não precisa de nada também vale; duas requisições, não.
    #[test]
    fn t175_rota_com_arquivo() {
        let base = "enum Forma\n    Pix\n    Cartao(integer)\nend\n\
                    enum Tipo\n    Fixo\n    Avulso\nend\n\
                    record Recibo\n    descricao: string\n    tipo: Tipo\n    foto: web.Arquivo  tamanho_maximo \"5 MB\", tipos \"image/png\"\n    anexos: {web.Arquivo}\nend\n\
                    record Interno\n    foto: web.Arquivo\nend\n\
                    record ComRecord\n    foto: web.Arquivo\n    dentro: Interno\nend\n\
                    record ComEnum\n    foto: web.Arquivo?\n    forma: Forma\nend\n\
                    record SoDentro\n    dentro: Interno\nend\n\
                    function cria(r: Recibo): string\n    return r.foto:nome() .. r.foto:tipo() .. r.foto:tamanho()\nend\n\
                    function com_record(r: ComRecord): string\n    return \"\"\nend\n\
                    function com_enum(r: ComEnum): string\n    return \"\"\nend\n\
                    function so_dentro(r: SoDentro): string\n    return \"\"\nend\n\
                    function direto(foto: web.Arquivo): string\n    return \"\"\nend\n\
                    function devolve(r: Recibo): Recibo\n    return r\nend\n";
        let com = |rotas: &str| format!("import tarefas\nimport auth\nimport web\n{base}rotas web\n    {rotas}\nend\n");
        let (checado, _) = check_com(&programa(&com("post \"/r\" -> cria")), Contexto::principal(exports()))
            .unwrap_or_else(|e| panic!("{e:?}"));
        let envio = checado.program.iter().find_map(|t| match t {
            TypedTopLevel::Rotas { rotas, .. } => Some(rotas[0].envio),
            _ => None,
        });
        assert_eq!(envio, Some(true));
        for (rotas, trecho) in [
            (
                "post \"/r\" -> com_record",
                "o parâmetro 'r' de 'com_record' tem arquivo e vem em multipart/form-data, que leva \
                 escalares, enums sem dados, web.Arquivo, e `T?` ou lista deles: o campo 'dentro' de \
                 ComRecord é Interno.",
            ),
            ("post \"/r\" -> com_enum", "o campo 'forma' de ComEnum é Forma."),
            (
                "post \"/r\" -> so_dentro",
                "SoDentro não tem forma JSON: o campo 'dentro' de 'SoDentro': o campo 'foto' de \
                 'Interno': o tipo opaco 'web.Arquivo' não tem forma JSON.",
            ),
            (
                "post \"/r\" -> direto",
                "o parâmetro 'foto' de 'direto' é web.Arquivo, e um arquivo vem num campo do record do \
                 corpo: declare um record com o campo 'foto: web.Arquivo' e receba o record.",
            ),
            ("get \"/r\" -> cria", "a query só traz escalares e enums sem dados: o campo 'foto' de Recibo é web.Arquivo"),
            ("post \"/r\" -> devolve", "'devolve' devolve Recibo, que não vira resposta"),
        ] {
            let e = erro(&com(rotas));
            assert!(e.contains(trecho), "{rotas}:\n{e}");
        }
    }

    #[test]
    fn t174_middleware_sem_a_requisicao() {
        let base = "modelo Conta\n    nome: string\n    admin: boolean\nend\n\
                    function atual(req: web.Requisicao): Conta?\n    return Conta.buscar(1)\nend\n\
                    function livre(): string\n    return \"\"\nend\n\
                    function exige_admin(u: Conta): web.Resposta?\n    if u.admin then\n        return nil\n    end\n    return web.proibido()\nend\n\
                    function manutencao(): web.Resposta?\n    return nil\nend\n\
                    function duas(a: web.Requisicao, b: web.Requisicao): web.Resposta?\n    return nil\nend\n";
        let fonte = format!(
            "import tarefas\nimport auth\nimport web\n{base}rotas web\n    usuario -> atual\n    \
             grupo \"/admin\" com exige_admin, manutencao\n        get \"/\" -> livre\n    end\nend\n"
        );
        let (checado, _) = check_com(&programa(&fonte), Contexto::principal(exports())).unwrap_or_else(|e| panic!("{e:?}"));
        let rotas = checado
            .program
            .iter()
            .find_map(|t| match t {
                TypedTopLevel::Rotas { rotas, .. } => Some(rotas.clone()),
                _ => None,
            })
            .expect("rotas");
        assert_eq!(rotas[0].usuario, UsoDoUsuario::Exigido);
        assert_eq!(rotas[0].middlewares[0].args, [ArgDeMiddleware::Usuario]);
        assert!(rotas[0].middlewares[1].args.is_empty());
        let e = erro(&format!(
            "import tarefas\nimport auth\nimport web\n{base}rotas web\n    usuario -> atual\n    \
             grupo \"/d\" com duas\n        get \"/\" -> livre\n    end\nend\n"
        ));
        assert!(e.contains("o middleware 'duas' recebe, se precisar, a web.Requisicao e o usuário"), "{e}");
        // Sem `usuario -> f`, a requisição também pode faltar.
        let sem = format!(
            "import tarefas\nimport auth\nimport web\n{base}rotas web\n    grupo \"/m\" com manutencao\n        get \"/\" -> livre\n    end\nend\n"
        );
        check_com(&programa(&sem), Contexto::principal(exports())).unwrap_or_else(|e| panic!("{e:?}"));
    }

    #[test]
    fn t172_usuario_por_tipo() {
        let base = "modelo Conta\n    nome: string\n    admin: boolean\nend\n\
                    record Outro\n    x: integer\nend\n\
                    function atual(req: web.Requisicao): Conta?\n    return Conta.buscar(1)\nend\n\
                    function grava_atual(req: web.Requisicao): Conta?\n    local c = Conta.criar({nome = \"x\", admin = false})\n    return c\nend\n\
                    function sem_req(): Conta?\n    return nil\nend\n\
                    function nao_opcional(req: web.Requisicao): Outro\n    return {x = 1}\nend\n\
                    function painel(u: Conta): string\n    return u.nome\nend\n\
                    function talvez(u: Conta?): string\n    if u ~= nil then\n        return u.nome\n    end\n    return \"\"\nend\n\
                    function livre(): string\n    return \"\"\nend\n\
                    function entrar(): string\n    return \"\"\nend\n\
                    function so_admin(req: web.Requisicao, u: Conta): web.Resposta?\n    if u.admin then\n        return nil\n    end\n    return web.status(403)\nend\n\
                    function mw_talvez(u: Conta?, req: web.Requisicao): web.Resposta?\n    return nil\nend\n\
                    function dois(req: web.Requisicao, a: Conta, b: Conta?): web.Resposta?\n    return nil\nend\n";
        let fonte = format!(
            "import tarefas\nimport auth\nimport web\n{base}rotas web\n    usuario -> atual\n    get \"/entrar\" -> entrar\n    \
             get \"/painel\" -> painel\n    get \"/talvez\" -> talvez\n    grupo \"/admin\" com so_admin\n        get \"/\" -> livre\n    end\n    \
             grupo \"/t\" com mw_talvez\n        get \"/\" -> livre\n    end\nend\n"
        );
        let (checado, _) = check_com(&programa(&fonte), Contexto::principal(exports())).unwrap_or_else(|e| panic!("{e:?}"));
        let (rotas, usuario) = checado
            .program
            .iter()
            .find_map(|t| match t {
                TypedTopLevel::Rotas { rotas, usuario, .. } => Some((rotas.clone(), usuario.clone())),
                _ => None,
            })
            .expect("rotas");
        let usuario = usuario.expect("o provedor");
        assert_eq!(usuario.funcao.to_string(), "atual");
        assert!(matches!(&usuario.tipo, Type::Record { name, .. } if name == "Conta"));
        assert_eq!(usuario.entrar.as_deref(), Some("/entrar"));
        let usos: Vec<(&str, UsoDoUsuario)> = rotas.iter().map(|r| (r.caminho.as_str(), r.usuario)).collect();
        assert_eq!(
            usos,
            [
                ("/entrar", UsoDoUsuario::Nenhum),
                ("/painel", UsoDoUsuario::Exigido),
                ("/talvez", UsoDoUsuario::Opcional),
                ("/admin", UsoDoUsuario::Exigido),
                ("/t", UsoDoUsuario::Opcional),
            ]
        );
        assert_eq!(rotas[1].parametros[0].origem, Origem::Usuario);
        assert_eq!(rotas[2].parametros[0].origem, Origem::UsuarioOpcional);
        assert_eq!(rotas[3].middlewares[0].args, [ArgDeMiddleware::Requisicao, ArgDeMiddleware::Usuario]);
        assert_eq!(rotas[4].middlewares[0].args, [ArgDeMiddleware::UsuarioOpcional, ArgDeMiddleware::Requisicao]);
        for (rotas, esperado) in [
            (
                "rotas web\n    usuario -> atual\n    get \"/a\" -> livre\nend\nrotas api\n    usuario -> atual\n    get \"/b\" -> livre\nend",
                "o programa já tem a função do usuário da linha",
            ),
            (
                "rotas web\n    grupo \"/g\"\n        usuario -> atual\n        get \"/a\" -> livre\n    end\nend",
                "`usuario -> f` vale para o programa inteiro: declare-o direto em `rotas`, fora do `grupo`.",
            ),
            (
                "rotas web\n    usuario -> sem_req\n    get \"/a\" -> livre\nend",
                "a função do usuário 'sem_req' recebe (req: web.Requisicao) e devolve o usuário que fez a \
                 requisição, ou `nil` (um `U?`, com U um record ou modelo); 'sem_req' é ",
            ),
            ("rotas web\n    usuario -> nao_opcional\n    get \"/a\" -> livre\nend", "a função do usuário 'nao_opcional' recebe"),
            ("rotas web\n    usuario -> nada\n    get \"/a\" -> livre\nend", "o `usuario -> f` 'nada' não foi declarado"),
            (
                "rotas web\n    usuario -> grava_atual\n    get \"/a\" -> livre\nend",
                "a função do usuário 'grava_atual' escreve no banco: ela roda em toda rota que recebe o \
                 usuário, inclusive nas `get`. Grave no login, no controlador.",
            ),
            (
                "rotas web\n    get \"/p\" -> painel\nend",
                "se é quem fez a requisição, declare `usuario -> f` em `rotas`.",
            ),
            (
                "rotas web\n    usuario -> atual\n    grupo \"/d\" com dois\n        get \"/a\" -> livre\n    end\nend",
                "o middleware 'dois' recebe, se precisar, a web.Requisicao e o usuário (Conta ou Conta?), \
                 cada um uma vez, e devolve web.Resposta?",
            ),
            (
                "rotas web\n    usuario -> atual\n    get \"/entrar\" -> entrar\n    grupo \"/x\"\n        get \"/entrar\" -> entrar\n    end\nend",
                "há mais de uma rota de entrar (entrar (/entrar) e entrar (/x/entrar))",
            ),
        ] {
            let e = erro(&format!("{base}{rotas}\n"));
            assert!(e.contains(esperado), "{rotas}\n→ {e}");
        }
        // Sem `usuario -> f`, o `U?` não tem de onde vir.
        let e = erro(&format!("{base}rotas web\n    get \"/t\" -> talvez\nend\n"));
        assert!(e.contains("o parâmetro 'u' de 'talvez' é Conta? e não tem de onde vir"), "{e}");
    }

    #[test]
    fn t152_get_que_escreve_e_permite_escrita() {
        // 5 linhas: as rotas começam na 4 do principal, depois dos 3 imports.
        let base = "modelo Nota\n    texto: string\nend\n\
                    function grava(): integer\n    return Nota.criar({texto = \"a\"}).id\nend\n\
                    function le(): integer\n    return Nota.contar()\nend\n\
                    function mw(req: web.Requisicao): web.Resposta?\n    local n = Nota.criar({texto = \"log\"})\n    return nil\nend\n";
        let rotas = checa(&format!(
            "{base}rotas api\n    post \"/g\" -> grava\n    get \"/l\" -> le\n    get \"/c\" -> grava permite escrita\nend\n"
        ))
        .unwrap_or_else(|e| panic!("{e}"));
        let marcas: Vec<(bool, bool)> = rotas.iter().map(|r| (r.escreve, r.permite_escrita)).collect();
        assert_eq!(marcas, [(true, false), (false, false), (true, true)]);
        assert_eq!(
            crate::codegen::tabela_de_rotas(&rotas),
            "POST    /g  grava  [escreve]\nGET     /l  le\nGET     /c  grava  [escreve: permite escrita]\n"
        );
        // A linha das rotas: 3 imports + 13 da base + `rotas api` = 18.
        for (rota, esperado) in [
            (
                "    get \"/x\" -> grava",
                "18: a rota `get \"/x\"` chama o controlador 'grava', que escreve no banco: um GET não \
                 muda dados (o navegador pode pré-buscá-lo, e um link basta para dispará-lo). Use \
                 post, put, patch ou delete; se for mesmo preciso, escreva `permite escrita` depois \
                 do controlador.",
            ),
            (
                "    grupo \"/a\" com mw\n        get \"/y\" -> le\n    end",
                "19: a rota `get \"/a/y\"` chama o middleware 'mw', que escreve no banco",
            ),
            ("    post \"/p\" -> grava permite escrita", "18: `permite escrita` só vale num `get`: a rota `post \"/p\"` já pode escrever."),
            (
                "    get \"/z\" -> le permite escrita",
                "18: a rota `get \"/z\"` tem `permite escrita`, mas nem 'le' nem os middlewares dela escrevem no banco: tire o `permite escrita`.",
            ),
        ] {
            let e = erro(&format!("{base}rotas api\n{rota}\nend\n"));
            assert!(e.contains(esperado), "{rota}\n→ {e}");
        }
    }

    #[test]
    fn t139_como_tela_so_em_get_web_com_componente_de_props_json() {
        let base = "componente Pagina\n    prop n: integer\n    visao \"p.html\"\nend\n\
                    componente Bruta\n    prop r: web.Requisicao\n    visao \"b.html\"\nend\n\
                    function p(): Pagina\n    return {n = 1}\nend\n\
                    function q(n: integer): Pagina?\n    return nil\nend\n\
                    function b(r: web.Requisicao): Bruta\n    return {r = r}\nend\n";
        let rotas = checa(&format!(
            "{base}rotas web\n    get \"/p\" -> p como tela\n    get \"/q/{{n}}\" -> q como tela\n    get \"/r\" -> p\nend\n"
        ))
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(rotas[0].tela && rotas[1].tela && !rotas[2].tela);
        assert!(matches!(rotas[1].retorno, RetornoDeRota::Componente { opcional: true, .. }));
        for (rotas, esperado) in [
            ("rotas web\n    post \"/p\" -> p como tela\nend\n", "`como tela` só vale em `get`: uma tela é uma página que se abre, e esta rota é `post`."),
            ("rotas api\n    get \"/p\" -> p como tela\nend\n", "`como tela` só vale em `rotas web`"),
            ("rotas web\n    get \"/b\" -> b como tela\nend\n", "as props de 'Bruta' vão ao navegador em JSON para montar a tela, e "),
        ] {
            let e = erro(&format!("{base}{rotas}"));
            assert!(e.contains(esperado), "{rotas}\n→ {e}");
        }
    }

    /// O principal com rotas e os usos de `rota(...)`, já conferidos: as
    /// rotas e as mensagens, uma por linha.
    fn usos_de_rota(corpo: &str) -> (Vec<RotaChecada>, Vec<UsoDeRota>, String) {
        let fonte = format!(
            "import tarefas\nimport auth\nimport web\n\
             rotas web\n    get \"/\" -> pagina\n    get \"/p/{{id}}/{{slug}}\" -> produto\n    \
             recurso \"/t\" -> tarefas apenas lista, mostra\nend\n\
             rotas api \"/api\"\n    get \"/p/{{id}}/{{slug}}\" -> produto\nend\n\
             function pagina(): string\n    return \"\"\nend\n\
             function produto(id: integer, slug: string): string\n    return slug\nend\n{corpo}"
        );
        let (checado, _) = check_com(&programa(&fonte), Contexto::principal(exports()))
            .unwrap_or_else(|e| panic!("{e:?}"));
        let rotas = checado
            .program
            .iter()
            .find_map(|t| match t {
                TypedTopLevel::Rotas { rotas, .. } => Some(rotas.clone()),
                _ => None,
            })
            .expect("rotas");
        let erros = confere_usos_de_rota(&checado.rotas_usadas, Some(&rotas));
        let texto = erros.iter().map(|e| format!("{}:{}: {}", e.loc.line, e.loc.col, e.message)).collect::<Vec<_>>().join("\n");
        (rotas, checado.rotas_usadas, texto)
    }

    #[test]
    fn t158_nomes_das_rotas_e_usos_de_rota() {
        let (rotas, usos, erros) = usos_de_rota(
            "function links(id: integer): string\n    return rota(\"pagina\") .. rota(\"tarefas.mostra\", id) .. rota(\"tarefas.lista\")\nend\n",
        );
        let nomes: Vec<&str> = rotas.iter().map(|r| r.nome.as_str()).collect();
        assert_eq!(nomes, ["pagina", "produto", "tarefas.lista", "tarefas.mostra", "produto"]);
        assert_eq!(erros, "");
        let caminhos: Vec<Vec<ParteDaRota>> = usos.iter().map(|u| u.caminho.get().expect("preenchido").clone()).collect();
        assert_eq!(
            caminhos,
            [
                vec![ParteDaRota::Texto("/".into())],
                vec![ParteDaRota::Texto("/t/".into()), ParteDaRota::Arg(0)],
                vec![ParteDaRota::Texto("/t".into())],
            ]
        );
        assert_eq!(
            partes_do_caminho("/p/{id}/{slug}/editar"),
            [
                ParteDaRota::Texto("/p/".into()),
                ParteDaRota::Arg(0),
                ParteDaRota::Texto("/".into()),
                ParteDaRota::Arg(1),
                ParteDaRota::Texto("/editar".into()),
            ]
        );
        // Os erros que só o driver vê, com a posição do `rota(`.
        let casos = [
            (
                "rota(\"tarefa.mostra\", 1)",
                "não há rota com o nome 'tarefa.mostra' (o nome é o controlador como está em `rotas`, e o `titan rotas` os mostra): quis dizer 'tarefas.mostra'?",
            ),
            (
                "rota(\"sumida\")",
                "não há rota com o nome 'sumida' (o nome é o controlador como está em `rotas`, e o `titan rotas` os mostra): as rotas do programa são 'pagina', 'produto', 'tarefas.lista' ou 'tarefas.mostra'.",
            ),
            (
                "rota(\"produto\", 1, \"a\")",
                "o nome 'produto' é de mais de uma rota (GET /p/{id}/{slug} e GET /api/p/{id}/{slug}): o nome vem do controlador, então dê a cada rota a sua função.",
            ),
            (
                "rota(\"tarefas.mostra\")",
                "a rota 'tarefas.mostra' (GET /t/{id}) recebe 1 no caminho ({id}), e `rota` recebeu 0 argumento(s) depois do nome.",
            ),
            (
                "rota(\"pagina\", 1)",
                "a rota 'pagina' (GET /) não tem parâmetros no caminho, e `rota` recebeu 1 argumento(s) depois do nome.",
            ),
        ];
        for (uso, esperado) in casos {
            let (_, _, erros) = usos_de_rota(&format!("function f(): string\n    return {uso}\nend\n"));
            assert_eq!(erros, format!("19:12: {esperado}"), "{uso}");
        }
        let (_, _, erros) = usos_de_rota("function f(): string\n    return rota(\"tarefas.mostra\", \"7\")\nend\n");
        assert_eq!(erros, "19:35: o argumento 1 de `rota(\"tarefas.mostra\", ...)` é o '{id}' de /t/{id}, que é integer; veio string.");
        // Sem `rotas` no programa.
        let uso = UsoDeRota { loc: Loc { line: 3, col: 5 }, nome: "x".into(), args: vec![], caminho: CaminhoDaRota::default() };
        let erros = confere_usos_de_rota(&[uso], None);
        assert_eq!(erros[0].message, "`rota(...)` monta o caminho de uma rota declarada em `rotas`, e este programa não tem `rotas`.");
        // Os erros do checker: o nome não é literal, o argumento não vai no
        // caminho; e um `rota` do programa esconde o embutido.
        let e = erro("function f(nome: string): string\n    return rota(nome)\nend\n");
        assert!(e.contains("o primeiro argumento de `rota` é o nome da rota, entre aspas"), "{e}");
        let e = erro("function f(): string\n    return rota(\"pagina\", 1.5)\nend\n");
        assert!(e.contains("o argumento 1 de `rota` vai no caminho e precisa ser integer ou string, não float."), "{e}");
        let (_, usos, erros) = usos_de_rota("function rota(x: string): string\n    return x\nend\nfunction f(): string\n    return rota(\"qualquer\")\nend\n");
        assert!(usos.is_empty() && erros.is_empty());
    }

    #[test]
    fn t129_tabela_plana_com_origens_e_retornos() {
        let rotas = checa(
            r#"
rotas api "/api" com auth.token
    recurso "/tarefas" -> tarefas
    get "/busca" -> tarefas.busca
    grupo "/admin" com auth.registra
        get "/" -> pagina
    end
end

rotas web
    get "/" -> pagina
end

function pagina(): string
    return "<h1>oi</h1>"
end
"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let tabela: Vec<String> = rotas
            .iter()
            .map(|r| {
                let mws: Vec<String> = r.middlewares.iter().map(Middleware::to_string).collect();
                format!("{} {} -> {} [{}]", r.metodo.http(), r.caminho, r.controlador, mws.join(","))
            })
            .collect();
        assert_eq!(
            tabela,
            [
                "GET /api/tarefas -> tarefas.lista [auth.token]",
                "POST /api/tarefas -> tarefas.cria [auth.token]",
                "GET /api/tarefas/{id} -> tarefas.mostra [auth.token]",
                "PUT /api/tarefas/{id} -> tarefas.atualiza [auth.token]",
                "DELETE /api/tarefas/{id} -> tarefas.remove [auth.token]",
                "GET /api/busca -> tarefas.busca [auth.token]",
                "GET /api/admin -> pagina [auth.token,auth.registra]",
                "GET / -> pagina []",
            ]
        );
        let origens = |i: usize| -> Vec<(String, Origem)> {
            rotas[i].parametros.iter().map(|p| (p.nome.clone(), p.origem)).collect()
        };
        assert_eq!(origens(0), [("filtro".to_string(), Origem::QueryRecord)]);
        assert_eq!(origens(1), [("nova".to_string(), Origem::Corpo)]);
        assert_eq!(
            origens(3),
            [("id".to_string(), Origem::Caminho), ("dados".to_string(), Origem::Corpo)]
        );
        assert_eq!(
            origens(5),
            [
                ("q".to_string(), Origem::Query),
                ("limite".to_string(), Origem::Query),
                ("req".to_string(), Origem::Requisicao)
            ]
        );
        assert!(matches!(&rotas[0].retorno, RetornoDeRota::Json(Type::Array { .. })));
        assert!(matches!(&rotas[2].retorno, RetornoDeRota::Opcional(Type::Record { name, .. }) if name == "Tarefa"));
        assert_eq!(rotas[4].retorno, RetornoDeRota::Nada);
        assert_eq!(rotas[5].retorno, RetornoDeRota::Resposta);
        // `string` é JSON em `rotas api` e HTML em `rotas web`.
        assert_eq!(rotas[6].retorno, RetornoDeRota::Json(Type::String));
        assert_eq!(rotas[7].retorno, RetornoDeRota::Html);
        assert_eq!(rotas[0].acao.as_deref(), Some("lista"));
        assert_eq!(rotas[5].acao, None);
        assert_eq!(rotas[0].tipo, TipoDeRotas::Api);
        assert_eq!(rotas[7].tipo, TipoDeRotas::Web);
    }

    #[test]
    fn t129_recurso_web_tem_os_formularios_e_o_filtro_escolhe() {
        let rotas = checa(
            "rotas web\n    recurso \"/t\" -> tarefas apenas lista, mostra\n    recurso \"/u\" -> tarefas exceto novo, edita, cria, atualiza, remove\nend\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let tabela: Vec<String> = rotas.iter().map(|r| format!("{} {}", r.metodo.http(), r.caminho)).collect();
        assert_eq!(tabela, ["GET /t", "GET /t/{id}", "GET /u", "GET /u/{id}"]);
        // Sem `apenas`, `rotas web` exige `novo` e `edita`, que o módulo
        // não tem.
        let e = erro("rotas web\n    recurso \"/t\" -> tarefas\nend\n");
        assert!(e.contains("o recurso '/t' precisa da função 'tarefas.novo' (a ação 'novo'); declare-a em 'tarefas', ou tire a ação com `exceto novo`."), "{e}");
        assert!(e.contains("'tarefas.edita'"), "{e}");
    }

    #[test]
    fn t129_erros_de_resolucao() {
        let casos = [
            ("rotas api\n    get \"/a\" -> sumido.f\nend\n", "o módulo 'sumido' de 'sumido.f' não foi importado: acrescente `import sumido` no começo do arquivo."),
            ("rotas api\n    get \"/a\" -> web.texto\nend\n", "'web.texto' é da capability 'web'; o controlador de uma rota é uma função Titan do programa."),
            ("rotas api\n    get \"/a\" -> tarefas.nada\nend\n", "o módulo 'tarefas' não tem a função 'nada'."),
            ("rotas api\n    get \"/a\" -> tarefas.interna\nend\n", "'tarefas.interna' é `local` em 'tarefas' e não pode ser o controlador de uma rota; tire o `local`."),
            ("rotas api\n    get \"/a\" -> solta\nend\n", "o controlador 'solta' não foi declarado"),
            ("rotas api\n    get \"/a\" -> f\nend\nlocal function f(): integer\n    return 1\nend\n", "'f' é `local` e não pode ser o controlador de uma rota; tire o `local`."),
            ("rotas api com auth.errado\n    get \"/a\" -> tarefas.remove\nend\n", "o middleware 'auth.errado' precisa ter a assinatura (web.Requisicao): web.Resposta? (a requisição pode faltar, se ele não a usa) — devolve `nil` para seguir, ou a resposta que interrompe a requisição; a dele é (integer): integer."),
            ("rotas api\n    get \"/a\" -> f como tela\nend\nfunction f(): integer\n    return 1\nend\n", "`como tela` só vale em `rotas web`"),
            ("rotas web\n    get \"/a\" -> f como tela\nend\nfunction f(): integer\n    return 1\nend\n", "`como tela` precisa de um controlador que devolva um componente com `visao`; 'f' não devolve."),
        ];
        for (fonte, esperado) in casos {
            let e = erro(fonte);
            assert!(e.contains(esperado), "{fonte}\n→ {e}");
        }
    }

    #[test]
    fn t129_erros_de_parametro_e_retorno() {
        let casos = [
            ("rotas api\n    get \"/a/{x}\" -> tarefas.mostra\nend\n", "o caminho '/a/{x}' tem '{x}', mas 'tarefas.mostra' não tem um parâmetro 'x'."),
            ("rotas api\n    get \"/n/{id}\" -> tarefas.nota\nend\n", "o parâmetro 'id' de 'tarefas.nota' vem do caminho ('{id}') e precisa ser integer ou string, não float."),
            ("rotas api\n    post \"/d\" -> tarefas.dois\nend\n", "'tarefas.dois' recebe dois records ('a' e 'b')"),
            ("rotas api\n    get \"/l\" -> tarefas.por_lista\nend\n", "o parâmetro 'filtro' de 'tarefas.por_lista' vem da query (`get` não tem corpo), e a query só traz escalares e enums sem dados: o campo 'tags' de ComLista é {string}."),
            ("rotas api\n    post \"/x\" -> tarefas.lista_de_numeros\nend\n", "o parâmetro 'xs' de 'tarefas.lista_de_numeros' é {integer} e não tem de onde vir"),
            ("rotas api\n    get \"/r\" -> tarefas.devolve_requisicao\nend\n", "'tarefas.devolve_requisicao' devolve web.Requisicao, que não vira resposta: o tipo opaco 'web.Requisicao' não tem forma JSON."),
        ];
        for (fonte, esperado) in casos {
            let e = erro(fonte);
            assert!(e.contains(esperado), "{fonte}\n→ {e}");
        }
        // Na mesma rota com corpo, a lista de tags é JSON e passa.
        checa("rotas api\n    post \"/l\" -> tarefas.por_lista\nend\n").unwrap_or_else(|e| panic!("{e}"));
    }

    #[test]
    fn t129_erros_de_recurso_e_conflitos() {
        let casos = [
            ("rotas api\n    recurso \"/t\" -> tarefas exceto novo\nend\n", "5: a ação 'novo' é de formulário e só existe em `rotas web`; em `rotas api` um recurso tem lista, cria, mostra, atualiza, remove."),
            ("rotas api\n    recurso \"/t\" -> tarefas apenas listar\nend\n", "'listar' não é uma ação de recurso; as ações são lista, cria, mostra, atualiza, remove."),
            ("rotas api\n    get \"/t/{id}\" -> tarefas.mostra\n    get \"/t/{id}\" -> tarefas.mostra\nend\n", "6: a rota GET /t/{id} já foi declarada na linha 5."),
            ("rotas api\n    recurso \"/t\" -> tarefas apenas mostra\n    get \"/t/{x}\" -> f\nend\nfunction f(x: integer): integer\n    return x\nend\n", "a rota GET /t/{x} é a mesma que GET /t/{id} (linha 5): só o nome do parâmetro muda."),
            ("rotas api\n    get \"/t/{id}\" -> tarefas.mostra\n    delete \"/t/{x}\" -> f\nend\nfunction f(x: integer)\nend\n", "'/t/{x}' e '/t/{id}' (linha 5) diferem só no nome dos parâmetros"),
            ("rotas api\n    get \"/_titan/saude\" -> tarefas.remove\nend\n", "o caminho '/_titan/saude' é do servidor gerado (os arquivos do cliente e a saúde do processo); escolha outro."),
            ("rotas api \"/docs\"\n    get \"/\" -> tarefas.remove\nend\n", "o caminho '/docs' é do servidor gerado (a documentação da API)"),
            ("rotas api\n    get \"/docs/app.js\" -> tarefas.remove\nend\n", "o caminho '/docs/app.js' é do servidor gerado (a documentação da API)"),
        ];
        for (fonte, esperado) in casos {
            let e = erro(fonte);
            assert!(e.contains(esperado), "{fonte}\n→ {e}");
        }
        // O mesmo caminho com métodos diferentes é o normal.
        checa("rotas api\n    get \"/t/{id}\" -> tarefas.mostra\n    delete \"/t/{id}\" -> tarefas.remove\nend\n")
            .unwrap_or_else(|e| panic!("{e}"));
    }

    #[test]
    fn t129_main_e_modulo_principal() {
        let e = erro("rotas api\n    get \"/a\" -> tarefas.remove\nend\nfunction main(args: {string}): integer\n    return 0\nend\n");
        assert!(e.contains("um programa com 'rotas' não declara 'main': o servidor gerado é o ponto de entrada."), "{e}");
        // Num módulo importado, `rotas` é erro.
        let fonte = "import tarefas\nrotas api\n    get \"/a\" -> tarefas.remove\nend\n";
        let erros = check_com(&programa(fonte), Contexto::importado(exports())).expect_err("importado");
        assert_eq!(
            erros[0].message,
            "'rotas' só pode ser declarada no módulo principal do programa: é ele que vira o servidor."
        );
    }

    #[test]
    fn t129_caminho_e_forma() {
        assert_eq!(junta("", "/a"), "/a");
        assert_eq!(junta("/api", "/"), "/api");
        assert_eq!(junta("/api", "/a"), "/api/a");
        assert_eq!(forma("/a/{id}/b/{x}"), "/a/{}/b/{}");
        assert_eq!(parametros_do_caminho("/a/{id}/b/{x}"), ["id", "x"]);
    }
}
