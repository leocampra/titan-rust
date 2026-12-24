//! `web.url(caminho)` (T181): o endereço inteiro de uma página, para um link
//! que sai do site (num e-mail).
//!
//! A base é o `TITAN_URL` (`https://loja.exemplo.com`), e nunca o `Host` da
//! requisição: quem pede "esqueci a senha" com outro `Host` faria o site
//! mandar à vítima um link para o endereço dele. Sem o `TITAN_URL`, um
//! servidor que só ouve na própria máquina usa o endereço em que ouve; um
//! que ouve na rede não sobe.

use std::net::SocketAddr;
use std::sync::OnceLock;

/// Onde o servidor ouve de verdade (a porta 0 escolhe uma).
static LOCAL: OnceLock<SocketAddr> = OnceLock::new();

pub(crate) fn define_local(local: SocketAddr) {
    let _ = LOCAL.set(local);
}

/// A base sem a barra do fim, ou o que falta configurar.
fn base(publico: Option<&str>, endereco: &str, local: Option<SocketAddr>) -> Result<String, String> {
    if let Some(publico) = publico.map(str::trim).filter(|p| !p.is_empty()) {
        let uri: axum::http::Uri = publico.parse().map_err(|_| errada(publico))?;
        let vale = matches!(uri.scheme_str(), Some("http" | "https"))
            && uri.authority().is_some_and(|a| !a.host().is_empty() && !a.as_str().contains('@'))
            && uri.query().is_none()
            && !publico.contains('#');
        return if vale { Ok(publico.trim_end_matches('/').to_string()) } else { Err(errada(publico)) };
    }
    if let Some(local) = local.filter(|l| l.ip().is_loopback()) {
        return Ok(format!("http://{local}"));
    }
    let so_daqui = endereco.starts_with("localhost:")
        || endereco.parse::<SocketAddr>().is_ok_and(|e| e.ip().is_loopback());
    if local.is_none() && so_daqui {
        return Ok(format!("http://{endereco}"));
    }
    Err("este programa manda links para fora do site (`web.url`): diga o endereço público dele em TITAN_URL, \
         como https://loja.exemplo.com."
        .to_string())
}

fn errada(publico: &str) -> String {
    format!("TITAN_URL é o endereço público do site, como https://loja.exemplo.com, e é '{publico}'.")
}

fn do_ambiente() -> Result<String, String> {
    let publico = std::env::var("TITAN_URL").ok();
    let endereco = std::env::var("TITAN_ENDERECO").unwrap_or_else(|_| "127.0.0.1:8000".to_string());
    base(publico.as_deref(), &endereco, LOCAL.get().copied())
}

/// O programa que chama `web.url` confere o endereço ao subir, e não na
/// hora de mandar o link.
pub fn confere_url() -> Result<(), String> {
    do_ambiente().map(|_| ())
}

/// `web.url(caminho)`.
pub fn url(caminho: &str) -> String {
    if !caminho.starts_with('/') || caminho.starts_with("//") {
        titan_runtime::abortar(&format!("web.url: o caminho começa com uma barra só, como '/conta', e veio '{caminho}'."));
    }
    match do_ambiente() {
        Ok(base) => format!("{base}{caminho}"),
        Err(mensagem) => titan_runtime::abortar(&format!("web.url: {mensagem}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn de_onde_vem_a_base() {
        let local = |t: &str| Some(t.parse::<SocketAddr>().expect("endereço"));
        let ok = |p, e, l| base(p, e, l).expect("base");
        assert_eq!(ok(Some("https://loja.exemplo.com/"), "0.0.0.0:80", local("0.0.0.0:80")), "https://loja.exemplo.com");
        assert_eq!(ok(Some("http://10.0.0.5:8080/loja"), "0.0.0.0:80", None), "http://10.0.0.5:8080/loja");
        assert_eq!(ok(None, "127.0.0.1:0", local("127.0.0.1:41234")), "http://127.0.0.1:41234");
        assert_eq!(ok(Some(""), "127.0.0.1:8000", None), "http://127.0.0.1:8000");
        assert_eq!(ok(None, "localhost:8000", None), "http://localhost:8000");
        assert_eq!(ok(None, "[::1]:8000", None), "http://[::1]:8000");
        for (endereco, l) in [("0.0.0.0:80", None), ("0.0.0.0:80", local("0.0.0.0:80")), ("loja:80", None)] {
            assert!(base(None, endereco, l).expect_err(endereco).contains("TITAN_URL"), "{endereco}");
        }
        for errado in [
            "loja.exemplo.com",
            "ftp://loja.exemplo.com",
            "https://ana@loja.exemplo.com",
            "https://loja.exemplo.com?x=1",
            "https://loja.exemplo.com#x",
            "https:///x",
            "javascript:alert(1)",
        ] {
            assert!(base(Some(errado), "127.0.0.1:1", None).expect_err(errado).starts_with("TITAN_URL é"), "{errado}");
        }
    }
}
