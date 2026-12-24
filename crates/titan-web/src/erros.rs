//! As páginas de erro em HTML (T166).
//!
//! Quem pede HTML (o navegador, com `Accept: text/html`) e recebe um erro
//! do framework recebe uma página, e não o JSON da API: o 404 de um
//! caminho que não existe, o 403 do CSRF, o 413 do envio grande demais, o
//! 422 de uma query que não converte, o 500 de um erro de execução. A
//! página padrão é HTML simples, sem nada inline (cabe na CSP padrão), e a
//! de 500 mostra só o id da requisição. `erro -> f` nas `rotas web` troca
//! a página por um componente do programa.
//!
//! Ficam como estão:
//! - as `rotas api`, que respondem JSON a quem quer que peça;
//! - o corpo que o programa escolheu (`web.json`, `web.resposta`,
//!   `web.html`, `web.texto`). Um `web.status(404)`, sem corpo, ganha a
//!   página;
//! - o envio pelo `formulario.js` (`X-Titan-Form: 1`), que mostra o erro no
//!   próprio formulário, sem perder o que foi digitado.

use axum::extract::{MatchedPath, Request, State};
use axum::http::HeaderValue;
use axum::http::header::{ACCEPT, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::tela::Cliente;

/// A marca, nas extensões da resposta, do corpo que o programa escolheu:
/// a página de erro não o troca.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EscolhidaPeloPrograma;

/// `erro -> f` (T166) no servidor gerado: dados o status, a mensagem e o
/// id, o HTML do componente, ou a falha da função.
pub type PaginaDoPrograma = fn(u16, &str, &str) -> Result<String, String>;

/// O que o servidor gerado diz às páginas de erro.
#[derive(Clone, Copy)]
pub struct PaginasDeErro {
    /// Os caminhos das `rotas api`, como o roteador os casa
    /// (`/api/produtos/{id}`): o erro delas fica em JSON.
    pub api: &'static [&'static str],
    /// Os prefixos dos blocos de `rotas api` (`/api`): o caminho que não
    /// existe debaixo deles também responde JSON.
    pub prefixos_api: &'static [&'static str],
    /// `erro -> f` (T166): o HTML do componente do programa, dados o
    /// status, a mensagem (já como frase: maiúscula e ponto final) e o id
    /// da requisição. Se a função falhar (o
    /// `Err` de uma falível ou um erro de execução), o erro vai para o log
    /// com o id, e vale a página padrão.
    pub pagina: Option<PaginaDoPrograma>,
    /// O cliente, para a página do programa levar o CSS dos componentes.
    pub cliente: &'static Cliente,
}

impl PaginasDeErro {
    /// Sem `rotas api` conhecidas e sem página do programa.
    pub const PADRAO: PaginasDeErro = PaginasDeErro {
        api: &[],
        prefixos_api: &[],
        pagina: None,
        cliente: &Cliente::VAZIO,
    };

    /// O pedido é de uma `rota api`: a que casou, ou o caminho que não
    /// existe debaixo de um prefixo delas.
    fn da_api(&self, req: &Request) -> bool {
        match req.extensions().get::<MatchedPath>() {
            Some(m) => self.api.contains(&m.as_str()),
            None => {
                let caminho = req.uri().path();
                self.prefixos_api
                    .iter()
                    .any(|p| caminho.strip_prefix(p).is_some_and(|resto| resto.is_empty() || resto.starts_with('/')))
            }
        }
    }
}

/// O maior corpo de erro que a camada lê para achar a mensagem.
const LIMITE: usize = 64 * 1024;

/// A camada: troca o erro por uma página para quem pede HTML.
pub(crate) async fn camada(State(cfg): State<PaginasDeErro>, req: Request, next: Next) -> Response {
    let pede_html = req
        .headers()
        .get_all(ACCEPT)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|v| v.to_ascii_lowercase().contains("text/html"));
    let do_runtime = req.headers().get("x-titan-form").is_some_and(|v| v == "1");
    let da_api = cfg.da_api(&req);
    let id = req.headers().get("x-request-id").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let mut resposta = next.run(req).await;
    // T167 (ASVS V14.4.2): o JSON das `rotas api` vem como anexo. Quem o
    // abre direto no navegador baixa o arquivo, em vez de o navegador
    // interpretá-lo (o download refletido); o `fetch` não muda.
    let json = resposta
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|t| t.starts_with("application/json"));
    if da_api && json && !resposta.headers().contains_key(CONTENT_DISPOSITION) {
        resposta
            .headers_mut()
            .insert(CONTENT_DISPOSITION, HeaderValue::from_static("attachment; filename=\"api.json\""));
    }
    let status = resposta.status().as_u16();
    if !pede_html
        || da_api
        || status < 400
        || resposta.extensions().get::<EscolhidaPeloPrograma>().is_some()
        || do_runtime
    {
        return resposta;
    }
    let (mut partes, corpo) = resposta.into_parts();
    let bytes = axum::body::to_bytes(corpo, LIMITE).await.unwrap_or_default();
    let erro = Erro::de(status, &bytes);
    let do_programa = cfg.pagina.and_then(|f| {
        let falha = match std::panic::catch_unwind(|| f(status, &frase(&erro.mensagem), &id)) {
            Ok(Ok(html)) => return Some(html),
            Ok(Err(mensagem)) => mensagem,
            Err(carga) => crate::protecao::mensagem_do_panico(carga.as_ref()),
        };
        crate::servidor::registra_erro(&id, &format!("a página de erro do programa falhou: {falha}"));
        None
    });
    let nova = match do_programa {
        // O componente que é o documento inteiro, ou um pedaço dele, que
        // ganha a casca.
        Some(html) if html.contains("<head") => crate::tela::pagina(&html, cfg.cliente),
        Some(html) => crate::tela::pagina(&casca(&titulo(status), &html), cfg.cliente),
        None => crate::Resposta::nova(200, "text/html; charset=utf-8", pagina_padrao(status, &erro, &id)),
    }
    .into_response();
    // Os cabeçalhos da resposta original ficam (o cookie da sessão, o
    // `Allow` do 405, o id); o tipo e a CSP passam a ser os da página.
    let (nova_partes, nova_corpo) = nova.into_parts();
    partes.headers.remove(CONTENT_LENGTH);
    for nome in [CONTENT_TYPE, CONTENT_SECURITY_POLICY] {
        match nova_partes.headers.get(&nome) {
            Some(v) => {
                partes.headers.insert(nome, v.clone());
            }
            None => {
                partes.headers.remove(&nome);
            }
        }
    }
    Response::from_parts(partes, nova_corpo)
}

/// O erro, lido do corpo que o framework escreveu: `{"erro": m}` ou
/// `{"erros": {campo: m}}`. Outro corpo (o texto do axum, um vazio) fica
/// com a mensagem padrão do status.
struct Erro {
    mensagem: String,
    campos: Vec<(String, String)>,
}

impl Erro {
    fn de(status: u16, corpo: &[u8]) -> Erro {
        let json: Option<serde_json::Value> = serde_json::from_slice(corpo).ok();
        if let Some(erros) = json.as_ref().and_then(|j| j.get("erros")).and_then(|e| e.as_object()) {
            let campos: Vec<(String, String)> = erros
                .iter()
                .map(|(campo, m)| (campo.clone(), m.as_str().unwrap_or_default().to_string()))
                .collect();
            let mensagem = campos.iter().map(|(c, m)| format!("{c}: {m}")).collect::<Vec<_>>().join("; ");
            return Erro { mensagem, campos };
        }
        if let Some(m) = json.as_ref().and_then(|j| j.get("erro")).and_then(|m| m.as_str()) {
            return Erro { mensagem: m.to_string(), campos: Vec::new() };
        }
        let mensagem = match status {
            404 => "não encontrado".to_string(),
            413 => "o envio passou do limite de tamanho".to_string(),
            500..=599 => "erro interno".to_string(),
            s => titulo(s).to_lowercase(),
        };
        Erro { mensagem, campos: Vec::new() }
    }
}

/// O título da página de cada status.
fn titulo(status: u16) -> String {
    match status {
        400 => "Pedido inválido".to_string(),
        401 => "Entrada necessária".to_string(),
        403 => "Acesso negado".to_string(),
        404 => "Página não encontrada".to_string(),
        405 => "Método não permitido".to_string(),
        413 => "Envio grande demais".to_string(),
        415 => "Formato não aceito".to_string(),
        422 => "Dados inválidos".to_string(),
        429 => "Pedidos demais".to_string(),
        500 => "Erro interno".to_string(),
        503 => "Serviço indisponível".to_string(),
        s => format!("Erro {s}"),
    }
}

fn escapa(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// A frase com a primeira letra maiúscula e ponto no fim.
fn frase(s: &str) -> String {
    let mut c = s.trim().chars();
    let Some(primeira) = c.next() else {
        return String::new();
    };
    let mut f: String = primeira.to_uppercase().chain(c).collect();
    if !f.ends_with(['.', '!', '?']) {
        f.push('.');
    }
    f
}

/// A página padrão: HTML simples, sem estilo nem script (nada inline: a
/// CSP padrão vale nela). A de 5xx mostra só o id, sem detalhe do servidor.
fn pagina_padrao(status: u16, erro: &Erro, id: &str) -> String {
    let titulo = titulo(status);
    let corpo = match status {
        404 => "<p>Este endereço não existe aqui.</p>".to_string(),
        422 if !erro.campos.is_empty() => {
            let itens: String = erro
                .campos
                .iter()
                .map(|(c, m)| format!("<li><strong>{}</strong>: {}</li>", escapa(c), escapa(m)))
                .collect();
            format!("<p>Alguns dados não estão certos:</p><ul>{itens}</ul>")
        }
        500..=599 => format!(
            "<p>Algo deu errado aqui no servidor. Se for pedir ajuda, informe o código <code>{}</code>.</p>",
            escapa(id)
        ),
        _ => format!("<p>{}</p>", escapa(&frase(&erro.mensagem))),
    };
    casca(
        &titulo,
        &format!("<main><h1>{titulo}</h1>{corpo}<p><a href=\"/\">Voltar ao início</a></p></main>"),
    )
}

/// O documento em volta de um corpo.
fn casca(titulo: &str, corpo: &str) -> String {
    format!(
        "<!doctype html>\n<html lang=\"pt-BR\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{}</title></head><body>{corpo}</body></html>\n",
        escapa(titulo)
    )
}
