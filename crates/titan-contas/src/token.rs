//! A capability `token` (T170).
//!
//! - `token.novo()`: 32 bytes aleatórios em base64 (sem `+`, `/` nem `=`,
//!   para ir num URL). É o token de API e o de "sair de todos os
//!   aparelhos".
//! - `token.resumo(t)`: o SHA-256 em hexadecimal. É ele que se guarda no
//!   banco: quem lê o banco não tem o token.
//! - `token.assina(proposito, dados, minutos)` e
//!   `token.confere(proposito, t)`: um token que carrega os dados, assinado
//!   com HMAC-SHA256 e com a validade dentro dele. A chave sai do
//!   `TITAN_SEGREDO` e do propósito: o token de redefinir a senha não vale
//!   como o de confirmar o e-mail. A assinatura é comparada em tempo
//!   constante.
//!
//! O formato é `dados.expira.assinatura`, com os dados e a assinatura em
//! base64 e a expiração em segundos desde a época. Os dados não são
//! cifrados, só assinados: quem tem o token lê o que vai nele (o
//! `id:versao` do usuário, por exemplo), e não consegue mudá-lo.

use std::sync::LazyLock;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use hmac::{KeyInit, Mac};
use sha2::{Digest, Sha256};

type HmacSha256 = hmac::Hmac<Sha256>;

/// A chave dos tokens: do `TITAN_SEGREDO`, separada da chave da sessão pelo
/// rótulo. Sem ele, aleatória por processo: o token assinado não sobrevive
/// a um reinício.
static CHAVE: LazyLock<[u8; 32]> = LazyLock::new(|| match std::env::var("TITAN_SEGREDO") {
    Ok(segredo) if !segredo.is_empty() => {
        let mut h = Sha256::new();
        h.update(b"titan-token-v1\0");
        h.update(segredo.as_bytes());
        h.finalize().into()
    }
    _ => {
        crate::registra_aviso(
            "sem TITAN_SEGREDO: os tokens assinados usam uma chave aleatória deste processo e \
             deixam de valer num reinício.",
        );
        crate::aleatorio::<32>()
    }
});

/// A chave de um propósito: HMAC da chave mestra com o nome.
fn chave_do_proposito(proposito: &str) -> [u8; 32] {
    let mut mac = HmacSha256::new_from_slice(CHAVE.as_slice())
        .unwrap_or_else(|_| titan_runtime::abortar("token: chave inválida."));
    mac.update(b"titan-token-proposito\0");
    mac.update(proposito.as_bytes());
    mac.finalize().into_bytes().into()
}

fn mac_de(proposito: &str, carga: &str) -> HmacSha256 {
    let mut mac = HmacSha256::new_from_slice(&chave_do_proposito(proposito))
        .unwrap_or_else(|_| titan_runtime::abortar("token: chave inválida."));
    mac.update(carga.as_bytes());
    mac
}

/// `token.novo()`: 32 bytes aleatórios, em base64 para URL (43 letras).
pub fn novo() -> String {
    B64.encode(crate::aleatorio::<32>())
}

/// `token.resumo(t)`: o SHA-256 do token, em hexadecimal minúsculo.
pub fn resumo(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// `token.assina(proposito, dados, minutos)`: o token com os dados, que
/// vale pelos minutos dados.
pub fn assina(proposito: &str, dados: &str, minutos: i64) -> String {
    assina_em(proposito, dados, minutos, crate::agora_s())
}

fn assina_em(proposito: &str, dados: &str, minutos: i64, agora: i64) -> String {
    if minutos < 1 {
        titan_runtime::abortar(&format!(
            "token.assina: a validade precisa ser de pelo menos 1 minuto (veio {minutos})."
        ));
    }
    let expira = agora.saturating_add(minutos.saturating_mul(60));
    let carga = format!("{}.{expira}", B64.encode(dados.as_bytes()));
    let assinatura = B64.encode(mac_de(proposito, &carga).finalize().into_bytes());
    format!("{carga}.{assinatura}")
}

/// `token.confere(proposito, t)`: os dados, se o token é deste propósito,
/// não foi mexido e não venceu; senão `nil`.
pub fn confere(proposito: &str, token: &str) -> Option<String> {
    confere_em(proposito, token, crate::agora_s())
}

fn confere_em(proposito: &str, token: &str, agora: i64) -> Option<String> {
    let (carga, assinatura) = token.rsplit_once('.')?;
    let assinatura = B64.decode(assinatura).ok()?;
    // A comparação em tempo constante é a do `verify_slice`.
    mac_de(proposito, carga).verify_slice(&assinatura).ok()?;
    let (dados, expira) = carga.split_once('.')?;
    let expira: i64 = expira.parse().ok()?;
    if agora >= expira {
        return None;
    }
    String::from_utf8(B64.decode(dados).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn novo_e_aleatorio_e_vai_num_url() {
        let a = novo();
        assert_eq!(a.len(), 43);
        assert!(a.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'), "{a}");
        assert_ne!(a, novo());
    }

    #[test]
    fn resumo_e_o_sha256_em_hexadecimal() {
        assert_eq!(
            resumo("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn assinado_volta_com_os_dados_e_vence() {
        let t = assina_em("redefinir", "42:3", 30, 1_000);
        assert_eq!(confere_em("redefinir", &t, 1_000).as_deref(), Some("42:3"));
        assert_eq!(confere_em("redefinir", &t, 1_000 + 30 * 60 - 1).as_deref(), Some("42:3"));
        // Venceu.
        assert_eq!(confere_em("redefinir", &t, 1_000 + 30 * 60), None);
        // Outro propósito.
        assert_eq!(confere_em("confirmar", &t, 1_000), None);
        // Dados trocados, com a mesma assinatura.
        let (_, resto) = t.split_once('.').expect("ponto");
        let trocado = format!("{}.{resto}", B64.encode("1:3"));
        assert_eq!(confere_em("redefinir", &trocado, 1_000), None);
        // Validade esticada.
        let partes: Vec<&str> = t.split('.').collect();
        let esticado = format!("{}.{}.{}", partes[0], 9_999_999, partes[2]);
        assert_eq!(confere_em("redefinir", &esticado, 1_000), None);
        // Lixo.
        for lixo in ["", ".", "..", "a.b.c", "a.1.###", &t[..t.len() - 1]] {
            assert_eq!(confere_em("redefinir", lixo, 1_000), None, "{lixo}");
        }
    }

    #[test]
    fn dados_com_qualquer_texto() {
        let t = assina_em("x", "ação.com.pontos", 1, 0);
        assert_eq!(confere_em("x", &t, 0).as_deref(), Some("ação.com.pontos"));
    }
}
