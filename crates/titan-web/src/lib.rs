//! Capability `web` da linguagem Titan e runtime do servidor HTTP que o
//! `titanc` gera para um programa com `rotas` (Titan Web, Fatia 2, T127).
//!
//! Duas faces no mesmo crate:
//!
//! - **a capability `web`**, que o programa Titan importa (`import web`): os
//!   tipos opacos [`Requisicao`] e [`Resposta`] e as funções que montam uma
//!   resposta explícita (`web.redireciona`, `web.json`, ...). As funções
//!   seguem a ABI das capabilities: `integer` é `i64`, `string` chega como
//!   `&str`, e o receptor de um método chega como `&mut`;
//! - **o runtime do servidor**, que só o código gerado usa: o extrator
//!   [`Pedido`] (caminho, query e corpo, com os erros 400/404/422 em
//!   português), as conversões do retorno do controlador em resposta
//!   ([`json_de`], [`opcional`], ...), a proteção contra o erro de uma
//!   requisição derrubar o servidor ([`protegido`]) e o servidor em si
//!   ([`app`], [`iniciar`]), com os middlewares padrão.
//!
//! Nada aqui decide rota nem tipo: isso é do compilador, que conhece o
//! programa. O runtime só faz o que todo programa faz igual.

pub mod ao_fim;
mod aqui;
pub mod cache;
pub mod idioma;
pub mod arquivo;
pub mod ip;
mod protecao;
pub mod prontidao;
mod servidor;
pub mod erros;
pub mod formulario;
pub mod sessao;
mod url;
mod tela;

use std::borrow::Cow;
use std::collections::HashMap;

use axum::extract::{FromRequest, Request};
use axum::http::{HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

pub use aqui::{Respondido, atende_aqui, cookie_de_quem_entrou};
pub use arquivo::{Arquivo, DoEnvio, PedidoComArquivos};
pub use axum;
pub use erros::{PaginaDoPrograma, PaginasDeErro};
pub use protecao::{com_estado, protegido};
pub use url::{confere_url, url};
pub use servidor::{
    sobrepoe_metodo,
    Compartilhado, LIMITE_DO_CORPO, app, app_com_documentacao, app_com_erros, com_documentacao,
    compartilhar, iniciar, iniciar_com, iniciar_com_fundo, parada, registra_aviso, registra_tarefa,
    resultado_das_sementes, semear, trabalhar,
};
pub use tela::{
    Cliente, PREFIXO_DO_CLIENTE, TIPO_PROPS, com_cliente, navegacao_completa, pagina,
    pagina_da_tela, tela, tela_opcional, tipo_do_arquivo,
};

// ---- Resposta -------------------------------------------------------------

/// Uma resposta HTTP pronta: status, cabeçalhos e corpo. É o tipo opaco
/// `web.Resposta` do Titan, e também o que todo handler gerado devolve.
#[derive(Clone, Debug, PartialEq)]
pub struct Resposta {
    status: u16,
    cabecalhos: Vec<(String, String)>,
    corpo: Vec<u8>,
    /// T176: o corpo que chega aos poucos, no lugar de `corpo` (um arquivo
    /// guardado, que não passa inteiro pela memória).
    pedacos: Option<Pedacos>,
    /// O corpo foi o programa quem escolheu (`web.json`, `web.resposta`,
    /// `web.html`, `web.texto`): a página de erro (T166) não o troca.
    do_programa: bool,
}

/// O corpo em pedaços de uma [`Resposta`]. O `web.Resposta` do Titan é um
/// valor que se copia; o corpo é de quem responder primeiro (uma requisição
/// só responde uma vez).
#[derive(Clone)]
struct Pedacos(std::sync::Arc<std::sync::Mutex<Option<axum::body::Body>>>);

impl Pedacos {
    fn toma(&self) -> Option<axum::body::Body> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

impl std::fmt::Debug for Pedacos {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("(em pedaços)")
    }
}

impl PartialEq for Pedacos {
    fn eq(&self, outro: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &outro.0)
    }
}

const TIPO_JSON: &str = "application/json";
const TIPO_TEXTO: &str = "text/plain; charset=utf-8";
const TIPO_HTML: &str = "text/html; charset=utf-8";

impl Resposta {
    /// Acrescenta (ou troca) um cabeçalho que o runtime sabe ser válido.
    pub(crate) fn define(&mut self, nome: &str, valor: &str) {
        self.cabecalhos.retain(|(n, _)| !n.eq_ignore_ascii_case(nome));
        self.cabecalhos.push((nome.to_string(), valor.to_string()));
    }

    /// Uma resposta com status, `Content-Type` e corpo.
    pub fn nova(status: u16, tipo: &str, corpo: impl Into<Vec<u8>>) -> Self {
        Resposta {
            status,
            cabecalhos: vec![("content-type".to_string(), tipo.to_string())],
            corpo: corpo.into(),
            pedacos: None,
            do_programa: false,
        }
    }

    /// Uma resposta com o corpo em pedaços (T176), de `tamanho` bytes.
    pub fn em_pedacos(status: u16, tipo: &str, corpo: axum::body::Body, tamanho: u64) -> Self {
        let mut r = Resposta::nova(status, tipo, Vec::new());
        r.define("content-length", &tamanho.to_string());
        r.pedacos = Some(Pedacos(std::sync::Arc::new(std::sync::Mutex::new(Some(corpo)))));
        r
    }

    /// Uma resposta sem corpo nem `Content-Type`.
    pub fn vazia(status: u16) -> Self {
        Resposta {
            status,
            cabecalhos: Vec::new(),
            corpo: Vec::new(),
            pedacos: None,
            do_programa: false,
        }
    }

    /// O corpo que o programa escolheu (T166).
    fn do_programa(mut self) -> Self {
        self.do_programa = true;
        self
    }

    /// Uma resposta JSON com o texto já codificado.
    pub fn json_cru(status: u16, texto: String) -> Self {
        Resposta::nova(status, TIPO_JSON, texto)
    }

    pub fn status(&self) -> u16 {
        self.status
    }

    pub fn corpo(&self) -> &[u8] {
        &self.corpo
    }

    /// O valor de um cabeçalho (o último, se repetido), sem diferenciar
    /// maiúsculas no nome.
    pub fn cabecalho(&self, nome: &str) -> Option<&str> {
        self.cabecalhos
            .iter()
            .rev()
            .find(|(n, _)| n.eq_ignore_ascii_case(nome))
            .map(|(_, v)| v.as_str())
    }
}

impl IntoResponse for Resposta {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        // `Body` direto, e não `(status, Vec<u8>)`: a tupla poria
        // `application/octet-stream` até numa resposta vazia (204, 303).
        let escolhida = self.do_programa && !self.corpo.is_empty();
        let corpo = self.pedacos.and_then(|p| p.toma()).unwrap_or_else(|| self.corpo.into());
        let mut resposta = Response::new(corpo);
        *resposta.status_mut() = status;
        if escolhida {
            resposta.extensions_mut().insert(erros::EscolhidaPeloPrograma);
        }
        let cabecalhos = resposta.headers_mut();
        for (nome, valor) in self.cabecalhos {
            // Nome e valor já foram conferidos na entrada
            // (`resposta_define_cabecalho`); o que não converter é descartado.
            if let (Ok(n), Ok(v)) = (
                HeaderName::from_bytes(nome.as_bytes()),
                HeaderValue::from_str(&valor),
            ) {
                cabecalhos.insert(n, v);
            }
        }
        resposta
    }
}

/// O status de `web.*`, conferido: fora de 100..=599 é erro do programa.
fn status_valido(funcao: &str, status: i64) -> u16 {
    match u16::try_from(status) {
        Ok(s) if (100..=599).contains(&s) => s,
        _ => titan_runtime::abortar(&format!(
            "{funcao}: o status {status} não é um status HTTP (100 a 599)."
        )),
    }
}

/// `web.resposta(status, corpo)`: texto puro.
pub fn resposta(status: i64, corpo: &str) -> Resposta {
    Resposta::nova(status_valido("web.resposta", status), TIPO_TEXTO, corpo).do_programa()
}

/// `web.texto(corpo)`: texto puro, com status 200.
pub fn texto(corpo: &str) -> Resposta {
    Resposta::nova(200, TIPO_TEXTO, corpo).do_programa()
}

/// `web.html(corpo)`: uma página, com status 200.
pub fn html(corpo: &str) -> Resposta {
    Resposta::nova(200, TIPO_HTML, corpo).do_programa()
}

/// `web.json(status, corpo)`: o corpo já é JSON (de `json.codifica`).
pub fn json(status: i64, corpo: &str) -> Resposta {
    Resposta::json_cru(status_valido("web.json", status), corpo.to_string()).do_programa()
}

/// `web.redireciona(url)`: 303 See Other, o redirecionamento depois de um
/// formulário (o navegador segue com GET).
pub fn redireciona(url: &str) -> Resposta {
    if HeaderValue::from_str(url).is_err() {
        titan_runtime::abortar(&format!(
            "web.redireciona: o endereço {url:?} tem caracteres que não cabem num cabeçalho HTTP."
        ));
    }
    let mut r = Resposta::vazia(303);
    r.cabecalhos.push(("location".to_string(), url.to_string()));
    r
}

/// `web.status(status)`: só o status, sem corpo.
pub fn status(status: i64) -> Resposta {
    Resposta::vazia(status_valido("web.status", status))
}

/// `r.define_cabecalho(nome, valor)`: acrescenta (ou troca) um cabeçalho.
pub fn resposta_define_cabecalho(r: &mut Resposta, nome: &str, valor: &str) {
    if HeaderName::from_bytes(nome.as_bytes()).is_err() {
        titan_runtime::abortar(&format!(
            "define_cabecalho: {nome:?} não é um nome de cabeçalho HTTP válido."
        ));
    }
    if HeaderValue::from_str(valor).is_err() {
        titan_runtime::abortar(&format!(
            "define_cabecalho: o valor de {nome:?} tem caracteres que não cabem num cabeçalho HTTP."
        ));
    }
    r.cabecalhos.retain(|(n, _)| !n.eq_ignore_ascii_case(nome));
    r.cabecalhos
        .push((nome.to_ascii_lowercase(), valor.to_string()));
}

/// `r.status()`: o status da resposta.
pub fn resposta_status(r: &mut Resposta) -> i64 {
    i64::from(r.status)
}

// ---- conversões do retorno do controlador (código gerado) -----------------

/// O valor devolvido pelo controlador, em JSON, com status 200.
pub fn json_de<T: titan_json::serde::Serialize + ?Sized>(valor: &T) -> Resposta {
    Resposta::json_cru(200, titan_json::codifica(valor))
}

/// O valor criado por `cria` de um `recurso`, em JSON, com 201 Created.
pub fn criado<T: titan_json::serde::Serialize + ?Sized>(valor: &T) -> Resposta {
    Resposta::json_cru(201, titan_json::codifica(valor))
}

/// `T?`: `nil` vira 404; o resto, JSON com status 200.
pub fn opcional<T: titan_json::serde::Serialize>(valor: &Option<T>) -> Resposta {
    match valor {
        Some(v) => json_de(v),
        None => nao_encontrado(),
    }
}

/// `string` devolvida pelo controlador: texto puro, status 200.
pub fn texto_de(s: &str) -> Resposta {
    Resposta::nova(200, TIPO_TEXTO, s)
}

/// Controlador sem retorno: 204 No Content.
pub fn sem_conteudo() -> Resposta {
    Resposta::vazia(204)
}

/// 415 de um formulário enviado a uma rota cujo record não cabe num
/// formulário (T159): tem record, map ou lista de record dentro.
pub fn so_json(record: &str) -> Resposta {
    erro_json(
        415,
        &format!(
            "o record '{record}' tem campos que um formulário não manda (record, map ou lista de \
             record): envie o corpo em JSON."
        ),
    )
}

/// 405 de um `_metodo` numa rota de API (T159): ele vale só nas rotas web,
/// onde um formulário HTML não tem como mandar PUT nem DELETE.
pub fn metodo_de_formulario_na_api() -> Resposta {
    erro_json(
        405,
        "o `_metodo` de um formulário só vale nas rotas web: numa API, use o método HTTP de verdade.",
    )
}

/// T162: `volta` é um caminho deste site (`/...`, sem `//` nem `\` no
/// começo, sem caracteres de controle, só ASCII visível, como um cabeçalho
/// pede)? Senão, `None`: um endereço de fora não serve de volta
/// (redirecionamento aberto).
pub(crate) fn caminho_local(volta: &str) -> Option<String> {
    let ok = volta.starts_with('/')
        && !volta.starts_with("//")
        && !volta.contains('\\')
        && volta.len() <= 2048
        && volta.bytes().all(|b| b.is_ascii_graphic());
    ok.then(|| volta.to_string())
}

/// `web.proibido()` (T174): 403, com a mensagem em JSON. Numa rota `web`,
/// o navegador recebe a página "Acesso negado" (ou a do `erro -> f`); numa
/// `api`, o JSON.
pub fn proibido() -> Resposta {
    erro_json(403, "você não tem permissão para isto.")
}

/// `web.caminho_local(c)` (T173): `c` se é um caminho deste site (começa
/// com `/`, sem `//` nem `\` no começo, sem espaço nem controle), senão
/// `/`. É o destino de um `volta` que veio na query ou no formulário.
pub fn caminho_local_ou_inicio(c: &str) -> String {
    caminho_local(c).unwrap_or_else(|| "/".to_string())
}

/// T162: o caminho do `Referer` quando ele é deste site (o mesmo host).
fn caminho_do_referer(referer: &str, host: &str) -> Option<String> {
    let (_, resto) = referer.split_once("://")?;
    let (do_referer, caminho) = match resto.find('/') {
        Some(i) => (&resto[..i], &resto[i..]),
        None => (resto, "/"),
    };
    if servidor::sem_porta_padrao(do_referer) != servidor::sem_porta_padrao(host) {
        return None;
    }
    let caminho = caminho.split('#').next().unwrap_or("/");
    caminho_local(caminho)
}

/// 403 de uma alteração sem o token CSRF certo (T161).
pub fn proibido_csrf() -> Resposta {
    erro_json(
        403,
        "a página expirou ou o envio não veio dela (o token CSRF faltou ou não confere): recarregue \
         a página e tente de novo.",
    )
}

/// 404 com o corpo padrão.
pub fn nao_encontrado() -> Resposta {
    erro_json(404, "não encontrado")
}

/// 422 com os erros por campo (o caminho do campo → a mensagem), como o
/// `validar()` gerado os devolve.
pub fn invalido(erros: &HashMap<String, String>) -> Resposta {
    // T162: o envio de um formulário volta à página dele, com os erros e o
    // que foi enviado no flash (o PRG).
    if let Some(volta) = sessao::reexibe(erros) {
        return redireciona(&volta);
    }
    let mut corpo = serde_json::Map::new();
    let mut campos = serde_json::Map::new();
    let mut chaves: Vec<&String> = erros.keys().collect();
    chaves.sort();
    for chave in chaves {
        campos.insert(
            chave.clone(),
            serde_json::Value::String(erros[chave].clone()),
        );
    }
    corpo.insert("erros".to_string(), serde_json::Value::Object(campos));
    Resposta::json_cru(422, serde_json::Value::Object(corpo).to_string())
}

/// Um erro com corpo `{"erro": mensagem}`.
pub fn erro_json(status: u16, mensagem: &str) -> Resposta {
    let corpo = serde_json::json!({ "erro": mensagem });
    Resposta::json_cru(status, corpo.to_string())
}

/// 500 depois de um erro de execução ou de um erro falível que chegou ao
/// controlador: a mensagem vai para o log, com o id da requisição; o
/// cliente recebe só o id, para não vazar detalhe do servidor.
pub fn falhou(id: &str, mensagem: &str) -> Resposta {
    // T160: a sessão volta, como o banco e o estado.
    sessao::desfazer();
    servidor::registra_erro(id, mensagem);
    let corpo = serde_json::json!({ "erro": "erro interno", "id": id });
    Resposta::json_cru(500, corpo.to_string())
}

/// O erro falível de um controlador ou middleware: com campos (T151: as
/// regras do modelo ou o `unico`), o 422 da F2; sem, o 500 de [`falhou`].
pub fn falha(id: &str, erro: &titan_runtime::Erro) -> Resposta {
    sessao::desfazer();
    if erro.campos.is_empty() {
        falhou(id, &erro.mensagem)
    } else {
        invalido(&erro.campos.clone().into_iter().collect())
    }
}

// ---- Requisicao -----------------------------------------------------------

/// O tipo opaco `web.Requisicao`: o que o controlador ou o middleware pode
/// perguntar da requisição.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Requisicao {
    id: String,
    metodo: String,
    caminho: String,
    cabecalhos: Vec<(String, String)>,
    query: Vec<(String, String)>,
    corpo: String,
    /// O endereço do cliente (T170), pela conexão e pelos proxies de
    /// `TITAN_PROXIES`; vazio sem conexão.
    ip: String,
}

impl Requisicao {
    /// Monta a requisição a partir das partes do HTTP (o middleware não lê o
    /// corpo; o controlador recebe-o pelo [`Pedido`]).
    pub fn de_partes(partes: &axum::http::request::Parts) -> Self {
        let cabecalhos = partes
            .headers
            .iter()
            .filter_map(|(n, v)| {
                v.to_str()
                    .ok()
                    .map(|v| (n.as_str().to_string(), v.to_string()))
            })
            .collect();
        let query = partes
            .uri
            .query()
            .map(|q| {
                form_urlencoded::parse(q.as_bytes())
                    .map(|(k, v)| (k.into_owned(), v.into_owned()))
                    .collect()
            })
            .unwrap_or_default();
        Requisicao {
            id: partes
                .headers
                .get("x-request-id")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string(),
            metodo: partes.method.as_str().to_string(),
            caminho: partes.uri.path().to_string(),
            cabecalhos,
            query,
            corpo: String::new(),
            ip: ip::do_cliente(
                partes
                    .extensions
                    .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
                    .map(|c| c.0),
                &partes.headers,
            ),
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }
}

/// `req.metodo()`: `GET`, `POST`...
pub fn req_metodo(r: &mut Requisicao) -> String {
    r.metodo.clone()
}

/// `req.caminho()`: o caminho, sem a query.
pub fn req_caminho(r: &mut Requisicao) -> String {
    r.caminho.clone()
}

/// `req.cabecalho(nome)`: o valor, ou `nil`. O nome não diferencia
/// maiúsculas, como no HTTP.
pub fn req_cabecalho(r: &mut Requisicao, nome: &str) -> Option<String> {
    r.cabecalhos
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(nome))
        .map(|(_, v)| v.clone())
}

/// `req.query(nome)`: o primeiro valor do parâmetro na query, ou `nil`.
pub fn req_query(r: &mut Requisicao, nome: &str) -> Option<String> {
    r.query
        .iter()
        .find(|(n, _)| n == nome)
        .map(|(_, v)| v.clone())
}

/// `req.corpo()`: o corpo, como texto.
pub fn req_corpo(r: &mut Requisicao) -> String {
    r.corpo.clone()
}

/// `req.id()`: o id da requisição, o mesmo do log e do `X-Request-Id`.
pub fn req_id(r: &mut Requisicao) -> String {
    r.id.clone()
}

/// `req:ip()` (T170): o endereço do cliente. O `X-Forwarded-For` só conta
/// vindo de um proxy de `TITAN_PROXIES` (o módulo [`ip`]).
pub fn req_ip(r: &mut Requisicao) -> String {
    r.ip.clone()
}

/// `req:bearer()` (T170): o token de `Authorization: Bearer <token>`, ou
/// `nil`. O esquema não diferencia maiúsculas, como no HTTP.
pub fn req_bearer(r: &mut Requisicao) -> Option<String> {
    let valor = req_cabecalho(r, "authorization")?;
    let (esquema, token) = valor.trim().split_once(' ')?;
    let token = token.trim();
    (esquema.eq_ignore_ascii_case("bearer") && !token.is_empty() && !token.contains(' '))
        .then(|| token.to_string())
}

// ---- Pedido: o extrator dos handlers gerados ------------------------------

/// Tudo o que um handler gerado precisa de uma requisição: a
/// [`Requisicao`] (com o corpo já lido) e os parâmetros do caminho.
pub struct Pedido {
    requisicao: Requisicao,
    caminho: HashMap<String, String>,
    /// Os campos de um corpo `application/x-www-form-urlencoded` (T159), na
    /// ordem; `None` quando o corpo é de outro tipo.
    formulario: Option<Vec<(String, String)>>,
    /// O método veio do `_metodo` de um POST de formulário (T159).
    sobreposto: bool,
    /// O pedido foi feito dentro do processo, por um teste (T189).
    sem_csrf: bool,
    /// Os arquivos de um envio `multipart/form-data` (T175), pelo nome do
    /// campo, na ordem.
    arquivos: Vec<(String, Arquivo)>,
}

/// O tipo de um corpo de formulário HTML.
const TIPO_FORMULARIO: &str = "application/x-www-form-urlencoded";

/// O `Content-Type` diz formulário (o parâmetro `charset` não importa).
fn e_tipo_formulario(cabecalhos: &axum::http::HeaderMap) -> bool {
    cabecalhos
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|t| t.trim().eq_ignore_ascii_case(TIPO_FORMULARIO))
}

/// A marca, nas extensões da requisição, de que o método veio do
/// `_metodo` de um formulário (T159).
#[derive(Clone, Copy, Debug)]
pub(crate) struct MetodoDoFormulario;

impl<S: Send + Sync> FromRequest<S> for Pedido {
    type Rejection = Resposta;

    async fn from_request(req: Request, estado: &S) -> Result<Self, Self::Rejection> {
        let (partes, corpo) = req.into_parts();
        let e_formulario = e_tipo_formulario(&partes.headers);
        let mut pedido = Pedido::de_partes_sem_corpo(partes, estado).await;
        let requisicao = &mut pedido.requisicao;
        let bytes = match http_body_util::BodyExt::collect(http_body_util::Limited::new(
            corpo,
            LIMITE_DO_CORPO,
        ))
        .await
        {
            Ok(b) => b.to_bytes(),
            Err(_) => {
                return Err(erro_json(
                    413,
                    &format!("o corpo da requisição passa de {LIMITE_DO_CORPO} bytes."),
                ));
            }
        };
        requisicao.corpo = match String::from_utf8(bytes.to_vec()) {
            Ok(texto) => texto,
            Err(_) => return Err(erro_json(400, "o corpo da requisição não é UTF-8.")),
        };
        pedido.formulario = e_formulario.then(|| {
            form_urlencoded::parse(requisicao.corpo.as_bytes())
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect()
        });
        Ok(pedido)
    }
}

impl Pedido {
    /// O pedido com o caminho, a requisição e a marca do `_metodo`, sem ler
    /// o corpo: quem chama o lê (o JSON e o formulário aqui; o envio com
    /// arquivos no [`PedidoComArquivos`]).
    pub(crate) async fn de_partes_sem_corpo<S: Send + Sync>(
        mut partes: axum::http::request::Parts,
        estado: &S,
    ) -> Pedido {
        use axum::extract::FromRequestParts;
        let caminho = axum::extract::RawPathParams::from_request_parts(&mut partes, estado)
            .await
            .map(|ps| {
                ps.iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        Pedido {
            requisicao: Requisicao::de_partes(&partes),
            caminho,
            formulario: None,
            sobreposto: partes.extensions.get::<MetodoDoFormulario>().is_some(),
            sem_csrf: partes.extensions.get::<aqui::SemCsrf>().is_some(),
            arquivos: Vec::new(),
        }
    }

    /// Os campos de texto e os arquivos de um envio `multipart/form-data`
    /// (T175): o texto vale como formulário.
    pub(crate) fn recebe_envio(&mut self, textos: Vec<(String, String)>, arquivos: Vec<(String, Arquivo)>) {
        self.formulario = Some(textos);
        self.arquivos = arquivos;
    }
}

/// Um valor que vem da query string (o `T` de um parâmetro de controlador
/// fora do caminho e do corpo).
pub trait DaQuery: Sized {
    /// O nome do tipo, como o Titan o escreve, para a mensagem de erro.
    const TIPO: &'static str;
    /// O texto vazio é um valor (só a `string`); nos outros, `?pagina=`, que
    /// um formulário GET manda de um campo em branco, vale como não ter
    /// vindo (T182).
    const VAZIO_E_VALOR: bool = false;
    /// O que ocupa o lugar do parâmetro errado até a resposta 422.
    fn vazio() -> Self;
    /// `None` quando o parâmetro não veio; `Err` quando veio errado.
    fn converte(texto: Option<&str>) -> Result<Self, String>;
}

/// O parâmetro que veio, convertido; o enum do programa (T182) usa a mesma
/// mensagem dos outros.
pub fn obrigatorio<T>(
    texto: Option<&str>,
    converte: impl Fn(&str) -> Option<T>,
    tipo: &str,
) -> Result<T, String> {
    match texto {
        None => Err("obrigatório".to_string()),
        Some(t) => converte(t).ok_or_else(|| format!("esperava {tipo}, veio {t:?}")),
    }
}

impl DaQuery for i64 {
    const TIPO: &'static str = "integer";
    fn vazio() -> Self {
        Self::default()
    }
    fn converte(texto: Option<&str>) -> Result<Self, String> {
        obrigatorio(texto, |t| t.parse().ok(), Self::TIPO)
    }
}

impl DaQuery for f64 {
    const TIPO: &'static str = "float";
    fn vazio() -> Self {
        Self::default()
    }
    fn converte(texto: Option<&str>) -> Result<Self, String> {
        obrigatorio(
            texto,
            |t| t.parse::<f64>().ok().filter(|x| x.is_finite()),
            Self::TIPO,
        )
    }
}

/// T146: o texto canônico (`?valor=32.90`); vírgula ou expoente são erro.
impl DaQuery for titan_runtime::Decimal {
    const TIPO: &'static str = "decimal";
    fn vazio() -> Self {
        Self::default()
    }
    fn converte(texto: Option<&str>) -> Result<Self, String> {
        obrigatorio(texto, |t| titan_runtime::Decimal::de_texto(t).ok(), Self::TIPO)
    }
}

/// T147: `?de=2026-12-01`, e o instante em RFC 3339 com o fuso.
impl DaQuery for titan_runtime::Data {
    const TIPO: &'static str = "data";
    fn vazio() -> Self {
        Self::default()
    }
    fn converte(texto: Option<&str>) -> Result<Self, String> {
        obrigatorio(texto, titan_runtime::Data::de_texto, Self::TIPO)
    }
}

impl DaQuery for titan_runtime::DataHora {
    const TIPO: &'static str = "data_hora";
    fn vazio() -> Self {
        Self::default()
    }
    fn converte(texto: Option<&str>) -> Result<Self, String> {
        obrigatorio(texto, titan_runtime::DataHora::de_texto, Self::TIPO)
    }
}

impl DaQuery for bool {
    const TIPO: &'static str = "boolean";
    fn vazio() -> Self {
        Self::default()
    }
    fn converte(texto: Option<&str>) -> Result<Self, String> {
        obrigatorio(
            texto,
            |t| match t {
                "true" | "1" => Some(true),
                "false" | "0" => Some(false),
                _ => None,
            },
            Self::TIPO,
        )
    }
}

impl DaQuery for String {
    const TIPO: &'static str = "string";
    const VAZIO_E_VALOR: bool = true;
    fn vazio() -> Self {
        Self::default()
    }
    fn converte(texto: Option<&str>) -> Result<Self, String> {
        obrigatorio(texto, |t| Some(t.to_string()), Self::TIPO)
    }
}

/// Um campo de um corpo de formulário (T159), convertido do texto como na
/// query (as mesmas mensagens). O formulário HTML tem três costumes que o
/// JSON não tem, e cada tipo diz como os trata:
///
/// - o campo vazio vai como `""`: fora de `string`, isso é "não veio";
/// - a caixa de seleção desmarcada não vai: o `boolean` ausente é `false`;
/// - uma lista vai como a mesma chave repetida.
pub trait DoFormulario: Sized {
    /// `""` é um valor (só no `string`); nos outros tipos, é "não veio".
    const VAZIO_E_VALOR: bool = false;
    /// O valor ausente vale mesmo num campo com `padrao`: a caixa
    /// desmarcada é `false`, e a lista sem nada marcado é vazia.
    const AUSENCIA_E_VALOR: bool = false;
    /// O valor quando a chave não veio; `None` é obrigatório.
    fn ausente() -> Option<Self> {
        None
    }
    /// Os valores da chave, na ordem (pelo menos um).
    fn de_valores(valores: &[&str]) -> Result<Self, String>;
}

/// Os escalares: o último valor, pelo conversor da query.
macro_rules! do_formulario_pela_query {
    ($($t:ty),*) => {$(
        impl DoFormulario for $t {
            fn de_valores(valores: &[&str]) -> Result<Self, String> {
                <$t as DaQuery>::converte(valores.last().copied())
            }
        }
    )*};
}
do_formulario_pela_query!(i64, titan_runtime::Data, titan_runtime::DataHora);

/// O número como uma pessoa o digita num formulário: `149,90` e `1.149,90`
/// viram `149.90` e `1149.90`. Só a vírgula decide: sem ela, o texto fica como
/// está, e o ponto separa as casas (é assim que o `value` de um campo traz o
/// que está gravado). A query e o JSON seguem só com o ponto, e um idioma que
/// separa as casas com o ponto também: em inglês, `1,500` são mil e quinhentos.
fn com_ponto(texto: &str) -> Cow<'_, str> {
    let Some((inteira, casas)) = texto.split_once(',').filter(|_| idioma::virgula()) else {
        return Cow::Borrowed(texto);
    };
    let (sinal, digitos) = match inteira.strip_prefix('-') {
        Some(resto) => ("-", resto),
        None => ("", inteira),
    };
    let so_digitos = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let mut grupos = digitos.split('.');
    let primeiro = grupos.next().unwrap_or_default();
    let milhares = digitos.contains('.');
    if !so_digitos(casas)
        || !so_digitos(primeiro)
        || (milhares && primeiro.len() > 3)
        || !grupos.all(|g| g.len() == 3 && so_digitos(g))
    {
        return Cow::Borrowed(texto);
    }
    Cow::Owned(format!("{sinal}{}.{casas}", digitos.replace('.', "")))
}

macro_rules! do_formulario_com_virgula {
    ($($t:ty),*) => {$(
        impl DoFormulario for $t {
            fn de_valores(valores: &[&str]) -> Result<Self, String> {
                let digitado = valores.last().copied();
                let lido = digitado.map(com_ponto);
                // O erro mostra o que a pessoa digitou.
                <$t as DaQuery>::converte(lido.as_deref()).or_else(|_| <$t as DaQuery>::converte(digitado))
            }
        }
    )*};
}
do_formulario_com_virgula!(f64, titan_runtime::Decimal);

impl DoFormulario for String {
    const VAZIO_E_VALOR: bool = true;
    fn de_valores(valores: &[&str]) -> Result<Self, String> {
        Ok(valores.last().copied().unwrap_or_default().to_string())
    }
}

/// A caixa de seleção: marcada, vai `on` (ou o `value` dela); desmarcada,
/// não vai.
impl DoFormulario for bool {
    const AUSENCIA_E_VALOR: bool = true;
    fn ausente() -> Option<Self> {
        Some(false)
    }
    fn de_valores(valores: &[&str]) -> Result<Self, String> {
        match valores.last().copied().unwrap_or_default() {
            "on" | "true" | "1" => Ok(true),
            "false" | "0" => Ok(false),
            outro => Err(format!("esperava boolean, veio {outro:?}")),
        }
    }
}

impl<T: DoFormulario> DoFormulario for Option<T> {
    fn ausente() -> Option<Self> {
        Some(None)
    }
    fn de_valores(valores: &[&str]) -> Result<Self, String> {
        T::de_valores(valores).map(Some)
    }
}

impl<T: DoFormulario> DoFormulario for Vec<T> {
    const AUSENCIA_E_VALOR: bool = true;
    fn ausente() -> Option<Self> {
        Some(Vec::new())
    }
    fn de_valores(valores: &[&str]) -> Result<Self, String> {
        valores
            .iter()
            .enumerate()
            .map(|(i, v)| T::de_valores(&[v]).map_err(|e| format!("item {}: {e}", i + 1)))
            .collect()
    }
}

impl<T: DaQuery> DaQuery for Option<T> {
    const TIPO: &'static str = T::TIPO;
    fn vazio() -> Self {
        None
    }
    fn converte(texto: Option<&str>) -> Result<Self, String> {
        match texto {
            None => Ok(None),
            Some("") if !T::VAZIO_E_VALOR => Ok(None),
            Some(_) => T::converte(texto).map(Some),
        }
    }
}

impl Pedido {
    /// A [`Requisicao`], para o parâmetro `web.Requisicao` do controlador.
    /// O runtime do navegador pede a próxima tela (T139), e não a página.
    pub fn quer_props(&self) -> bool {
        self.requisicao
            .cabecalhos
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("accept") && v.contains(TIPO_PROPS))
    }

    pub fn requisicao(&self) -> Requisicao {
        self.requisicao.clone()
    }

    /// A resposta para quem não entrou numa rota que exige o usuário
    /// (T172):
    /// - nas `rotas api`, 401 em JSON com `WWW-Authenticate: Bearer`;
    /// - nas `rotas web`, 303 para a rota de entrar, com `?volta=` e o
    ///   caminho de agora quando o pedido é um `GET` (o formulário de
    ///   entrar devolve para lá);
    /// - nas `rotas web` sem rota de entrar, 401 (a página de erro).
    pub fn sem_usuario(&self, web: bool, entrar: Option<&str>) -> Resposta {
        const MENSAGEM: &str = "é preciso entrar para ver isto.";
        match (web, entrar) {
            (true, Some(entrar)) => {
                let r = &self.requisicao;
                let destino = if r.metodo == "GET" {
                    let mut volta = r.caminho.clone();
                    if !r.query.is_empty() {
                        let query = form_urlencoded::Serializer::new(String::new())
                            .extend_pairs(r.query.iter())
                            .finish();
                        volta = format!("{volta}?{query}");
                    }
                    let volta: String = form_urlencoded::byte_serialize(volta.as_bytes()).collect();
                    format!("{entrar}?volta={volta}")
                } else {
                    entrar.to_string()
                };
                redireciona(&destino)
            }
            (true, None) => erro_json(401, MENSAGEM),
            (false, _) => {
                let mut r = erro_json(401, MENSAGEM);
                r.cabecalhos.push(("www-authenticate".to_string(), "Bearer".to_string()));
                r
            }
        }
    }

    /// Um parâmetro `integer` do caminho. Texto que não é número dá 404: o
    /// endereço não nomeia recurso nenhum.
    pub fn caminho_inteiro(&self, nome: &str) -> Result<i64, Resposta> {
        let texto = self.caminho.get(nome).map(String::as_str).unwrap_or("");
        texto.parse().map_err(|_| {
            erro_json(
                404,
                &format!("o parâmetro '{nome}' do caminho precisa ser um integer, veio {texto:?}."),
            )
        })
    }

    /// Um parâmetro `string` do caminho, já decodificado (`%20` → espaço).
    pub fn caminho_texto(&self, nome: &str) -> Result<String, Resposta> {
        Ok(self.caminho.get(nome).cloned().unwrap_or_default())
    }

    /// Um parâmetro da query. O erro não sai na hora: vai para `erros`, e o
    /// handler responde 422 com todos de uma vez, depois de ler todos.
    pub fn query<T: DaQuery>(&self, nome: &str, erros: &mut HashMap<String, String>) -> T {
        let texto = self
            .requisicao
            .query
            .iter()
            .find(|(n, _)| n == nome)
            .map(|(_, v)| v.as_str());
        T::converte(texto).unwrap_or_else(|e| {
            erros.insert(nome.to_string(), e);
            T::vazio()
        })
    }

    /// Um campo de record da query com `padrao` (T118): ausente, vale o
    /// padrão; presente e errado, vai para `erros` como os outros.
    pub fn query_padrao<T: DaQuery>(
        &self,
        nome: &str,
        erros: &mut HashMap<String, String>,
        padrao: impl FnOnce() -> T,
    ) -> T {
        let veio = self.requisicao.query.iter().any(|(n, _)| n == nome);
        if veio {
            self.query(nome, erros)
        } else {
            padrao()
        }
    }

    /// O token CSRF da requisição (T161): o cabeçalho `X-Titan-CSRF` ou o
    /// campo `_csrf` do formulário.
    fn token_csrf(&self) -> Option<&str> {
        self.requisicao
            .cabecalhos
            .iter()
            .rev()
            .find(|(n, _)| n.eq_ignore_ascii_case("x-titan-csrf"))
            .map(|(_, v)| v.as_str())
            .or_else(|| {
                self.formulario
                    .iter()
                    .flatten()
                    .rev()
                    .find(|(k, _)| k == "_csrf")
                    .map(|(_, v)| v.as_str())
            })
    }

    /// T161: uma alteração de `rotas web` traz o token CSRF da sessão; sem
    /// ele, ou com um que não é desta sessão, 403.
    pub fn confere_csrf(&self) -> Result<(), Resposta> {
        if self.sem_csrf || self.token_csrf().is_some_and(sessao::confere_token) {
            Ok(())
        } else {
            Err(proibido_csrf())
        }
    }

    /// T161: numa alteração de `rotas api`, o token só é exigido quando a
    /// requisição traz o cookie da sessão (a API autenticada por cookie); a
    /// que se autentica pelo `Authorization` não muda.
    pub fn confere_csrf_da_api(&self) -> Result<(), Resposta> {
        if sessao::veio_com_cookie() { self.confere_csrf() } else { Ok(()) }
    }

    /// T162: numa alteração de `rotas web`, um envio de formulário pelo
    /// navegador (sem `X-Titan-Form: 1`, que é o do runtime e quer o 422
    /// em JSON) que falhar com erros de campo volta à página dele: o
    /// `_volta` do formulário, se for um caminho deste site; senão, o
    /// `Referer` deste site; senão, `/`.
    pub fn prepara_reexibicao(&self) {
        if !self.e_formulario() || self.cabecalho_ci("x-titan-form") == Some("1") {
            return;
        }
        let campos = self.formulario.as_deref().unwrap_or_default();
        let volta = campos
            .iter()
            .rev()
            .find(|(k, _)| k == "_volta")
            .and_then(|(_, v)| caminho_local(v))
            .or_else(|| {
                let referer = self.cabecalho_ci("referer")?;
                let host = self.cabecalho_ci("host")?;
                caminho_do_referer(referer, host)
            })
            .unwrap_or_else(|| "/".to_string());
        let enviados = campos
            .iter()
            .filter(|(k, _)| !matches!(k.as_str(), "_csrf" | "_metodo" | "_volta"))
            .cloned()
            .collect();
        sessao::prepara_reexibicao(sessao::Reexibicao {
            volta,
            acao: self.requisicao.caminho.clone(),
            enviados,
        });
    }

    /// Um cabeçalho da requisição, sem diferença de caixa no nome.
    fn cabecalho_ci(&self, nome: &str) -> Option<&str> {
        self.requisicao
            .cabecalhos
            .iter()
            .rev()
            .find(|(n, _)| n.eq_ignore_ascii_case(nome))
            .map(|(_, v)| v.as_str())
    }

    /// O corpo é um formulário HTML (T159).
    pub fn e_formulario(&self) -> bool {
        self.formulario.is_some()
    }

    /// O método veio do `_metodo` de um POST de formulário (T159).
    pub fn sobreposto(&self) -> bool {
        self.sobreposto
    }

    /// Os valores de um campo do formulário que contam para `T`.
    fn valores_do_formulario<T: DoFormulario>(&self, nome: &str) -> Vec<&str> {
        self.formulario
            .iter()
            .flatten()
            .filter(|(k, v)| k == nome && (T::VAZIO_E_VALOR || !v.is_empty()))
            .map(|(_, v)| v.as_str())
            .collect()
    }

    /// Um campo do formulário (T159). O erro vai para `erros`, e o handler
    /// responde com todos de uma vez.
    pub fn formulario<T: DoFormulario>(&self, nome: &str, erros: &mut HashMap<String, String>) -> Option<T> {
        let valores = self.valores_do_formulario::<T>(nome);
        let r = if valores.is_empty() {
            T::ausente().ok_or_else(|| "obrigatório".to_string())
        } else {
            T::de_valores(&valores)
        };
        r.map_err(|e| erros.insert(nome.to_string(), e)).ok()
    }

    /// Um campo de arquivo do envio (T175): `web.Arquivo` (obrigatório),
    /// `web.Arquivo?` ou `{web.Arquivo}`.
    pub fn arquivo<T: DoEnvio>(&self, nome: &str, erros: &mut HashMap<String, String>) -> Option<T> {
        let arquivos: Vec<Arquivo> = self
            .arquivos
            .iter()
            .filter(|(k, _)| k == nome)
            .map(|(_, a)| a.clone())
            .collect();
        T::de_arquivos(arquivos).map_err(|e| erros.insert(nome.to_string(), e)).ok()
    }

    /// Um campo do formulário com `padrao` (T118): ausente, vale o padrão
    /// (menos a caixa desmarcada e a lista vazia, que são valores).
    pub fn formulario_padrao<T: DoFormulario>(
        &self,
        nome: &str,
        erros: &mut HashMap<String, String>,
        padrao: impl FnOnce() -> T,
    ) -> Option<T> {
        if self.valores_do_formulario::<T>(nome).is_empty() && !T::AUSENCIA_E_VALOR {
            return Some(padrao());
        }
        self.formulario(nome, erros)
    }

    /// O corpo JSON como o tipo `T` do parâmetro. JSON malformado ou de
    /// outro formato dá 400, com a mensagem do `json.decodifica`.
    pub fn corpo<T: titan_json::serde::de::DeserializeOwned>(&self) -> Result<T, Resposta> {
        if self.e_formulario() {
            return Err(erro_json(
                415,
                "esta rota recebe o corpo em JSON (`Content-Type: application/json`), e não um formulário.",
            ));
        }
        if self.requisicao.corpo.trim().is_empty() {
            return Err(erro_json(
                400,
                "o corpo da requisição está vazio: esperava JSON.",
            ));
        }
        titan_json::decodifica(&self.requisicao.corpo).map_err(|e| erro_json(400, &e.mensagem))
    }

    /// O id da requisição, para o log de um erro.
    pub fn id(&self) -> &str {
        &self.requisicao.id
    }
}

/// Converte o resultado de um controlador já protegido ([`protegido`]) na
/// resposta: o valor pelo `converte`, o erro falível ou de execução em 500
/// (o falível com campos, em 422).
pub fn responde<T>(
    id: &str,
    resultado: Result<Result<T, titan_runtime::Erro>, String>,
    converte: impl FnOnce(T) -> Resposta,
) -> Resposta {
    match resultado {
        Ok(Ok(valor)) => converte(valor),
        Ok(Err(erro)) => falha(id, &erro),
        Err(mensagem) => falhou(id, &mensagem),
    }
}

#[cfg(test)]
mod tests;
