//! O programa atendido dentro do próprio processo, sem porta (T189): é por
//! aqui que os testes do `titan testar` pedem as páginas.
//!
//! O pedido passa por todas as camadas do servidor. Só o CSRF não é cobrado:
//! ele é do framework, que já o testa, e quem escreve um teste não tem uma
//! página aberta de onde tirar o token. A dispensa é uma marca nas extensões
//! do pedido, que nenhum pedido vindo da rede tem como trazer.

use std::net::SocketAddr;

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

/// A marca de um pedido feito aqui dentro.
#[derive(Clone)]
pub(crate) struct SemCsrf;

/// O que `app` respondeu: o status, os cabeçalhos e o corpo.
pub type Respondido = (u16, Vec<(String, String)>, Vec<u8>);

/// Um pedido ao `app`, como se viesse de `http://localhost`.
pub async fn atende_aqui(
    app: Router,
    metodo: &str,
    caminho: &str,
    cabecalhos: &[(String, String)],
    corpo: Vec<u8>,
) -> Result<Respondido, String> {
    if !caminho.starts_with('/') || caminho.starts_with("//") {
        return Err(format!("o caminho começa por uma `/` só, como \"/produtos\", e não é um endereço: {caminho:?}"));
    }
    let mut pedido = Request::builder().method(metodo).uri(caminho).header("host", "localhost");
    for (nome, valor) in cabecalhos {
        pedido = pedido.header(nome, valor);
    }
    let mut pedido = pedido.body(Body::from(corpo)).map_err(|e| format!("o pedido {metodo} {caminho} não é válido: {e}"))?;
    pedido.extensions_mut().insert(SemCsrf);
    pedido.extensions_mut().insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))));
    let resposta = match app.oneshot(pedido).await {
        Ok(r) => r,
        Err(nunca) => match nunca {},
    };
    let (partes, corpo) = resposta.into_parts();
    let corpo = corpo.collect().await.map_err(|e| format!("a resposta parou no meio: {e}"))?.to_bytes().to_vec();
    let cabecalhos = partes
        .headers
        .iter()
        .map(|(n, v)| (n.as_str().to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned()))
        .collect();
    Ok((StatusCode::as_u16(&partes.status), cabecalhos, corpo))
}

/// O cookie de quem entrou, sem passar pela página de entrar: o nome e o
/// valor.
pub fn cookie_de_quem_entrou(usuario: i64, versao: i64) -> (String, String) {
    crate::sessao::cookie_de_login(usuario, versao)
}
