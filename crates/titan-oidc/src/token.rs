//! O token de identidade: um JWS assinado pelo provedor (OpenID Connect
//! Core, 3.1.3.7).
//!
//! O algoritmo sai de uma lista de assimétricos, e a chave precisa ser do
//! tipo dele: nem `none`, nem um HMAC com a chave pública como segredo.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use ring::signature as s;
use serde_json::Value;

/// A diferença que se aceita entre o relógio do provedor e o daqui.
const FOLGA: i64 = 60;

/// O maior token que se lê.
const LIMITE: usize = 64 * 1024;

enum Material {
    Rsa { n: Vec<u8>, e: Vec<u8> },
    /// O ponto sem compressão: `0x04 || x || y`.
    P256(Vec<u8>),
    P384(Vec<u8>),
    Ed25519(Vec<u8>),
}

/// Uma chave pública do provedor.
pub(crate) struct Chave {
    kid: Option<String>,
    alg: Option<String>,
    material: Material,
}

impl Chave {
    /// `None` para uma chave que não serve para conferir assinatura.
    pub fn de_jwk(jwk: &Value) -> Option<Chave> {
        if jwk.get("use").is_some_and(|u| u != "sig") {
            return None;
        }
        let bytes = |campo: &str| B64.decode(jwk[campo].as_str()?).ok();
        let ponto = |tamanho: usize| {
            let (x, y) = (bytes("x")?, bytes("y")?);
            (x.len() == tamanho && y.len() == tamanho).then(|| [&[4u8][..], &x, &y].concat())
        };
        let material = match (jwk["kty"].as_str()?, jwk["crv"].as_str()) {
            ("RSA", _) => Material::Rsa { n: bytes("n")?, e: bytes("e")? },
            ("EC", Some("P-256")) => Material::P256(ponto(32)?),
            ("EC", Some("P-384")) => Material::P384(ponto(48)?),
            ("OKP", Some("Ed25519")) => Material::Ed25519(bytes("x")?),
            _ => return None,
        };
        let texto = |campo: &str| jwk[campo].as_str().map(str::to_string);
        Some(Chave { kid: texto("kid"), alg: texto("alg"), material })
    }

    /// A chave é do tipo que o algoritmo pede.
    fn serve(&self, alg: &str) -> bool {
        let tipo = match self.material {
            Material::Rsa { .. } => matches!(alg, "RS256" | "RS384" | "RS512" | "PS256" | "PS384" | "PS512"),
            Material::P256(_) => alg == "ES256",
            Material::P384(_) => alg == "ES384",
            Material::Ed25519(_) => matches!(alg, "EdDSA" | "Ed25519"),
        };
        tipo && self.alg.as_deref().is_none_or(|a| a == alg)
    }

    fn confere(&self, alg: &str, mensagem: &[u8], assinatura: &[u8]) -> bool {
        let com = |a: &'static dyn s::VerificationAlgorithm, chave: &[u8]| {
            s::UnparsedPublicKey::new(a, chave).verify(mensagem, assinatura).is_ok()
        };
        match &self.material {
            Material::Rsa { n, e } => {
                // De 2048 bits para cima.
                let a: &s::RsaParameters = match alg {
                    "RS256" => &s::RSA_PKCS1_2048_8192_SHA256,
                    "RS384" => &s::RSA_PKCS1_2048_8192_SHA384,
                    "RS512" => &s::RSA_PKCS1_2048_8192_SHA512,
                    "PS256" => &s::RSA_PSS_2048_8192_SHA256,
                    "PS384" => &s::RSA_PSS_2048_8192_SHA384,
                    "PS512" => &s::RSA_PSS_2048_8192_SHA512,
                    _ => return false,
                };
                s::RsaPublicKeyComponents { n, e }.verify(a, mensagem, assinatura).is_ok()
            }
            Material::P256(p) => com(&s::ECDSA_P256_SHA256_FIXED, p),
            Material::P384(p) => com(&s::ECDSA_P384_SHA384_FIXED, p),
            Material::Ed25519(x) => com(&s::ED25519, x),
        }
    }
}

/// Contra o que o token é conferido.
pub(crate) struct Esperado<'a> {
    pub emissor: &'a str,
    pub cliente: &'a str,
    pub nonce: &'a str,
    pub agora: i64,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Falha {
    /// Nenhuma das chaves é a do token: as guardadas podem estar velhas.
    ChaveDesconhecida,
    Invalido(&'static str),
}

impl std::fmt::Display for Falha {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Falha::ChaveDesconhecida => "a chave que o assinou não é uma das que o provedor publica",
            Falha::Invalido(m) => m,
        })
    }
}

/// O que o token diz, se ele vale. A assinatura vem antes de tudo o que ele
/// afirma.
pub(crate) fn confere(token: &str, chaves: &[Chave], esperado: &Esperado<'_>) -> Result<Value, Falha> {
    let dados = confere_assinatura(token, chaves)?;
    confere_dados(&dados, esperado).map_err(Falha::Invalido)?;
    Ok(dados)
}

fn confere_assinatura(token: &str, chaves: &[Chave]) -> Result<Value, Falha> {
    let malformado = || Falha::Invalido("ele não é um JWT assinado");
    if token.len() > LIMITE {
        return Err(Falha::Invalido("ele é grande demais"));
    }
    let partes: Vec<&str> = token.split('.').collect();
    let [cabecalho, dados, assinatura] = partes.as_slice() else {
        return Err(malformado());
    };
    let le = |parte: &str| -> Option<Value> { serde_json::from_slice(&B64.decode(parte).ok()?).ok() };
    let cabecalho_lido = le(cabecalho).ok_or_else(malformado)?;
    // Uma extensão que muda o sentido do token, e que aqui não se conhece.
    if cabecalho_lido.get("crit").is_some() {
        return Err(Falha::Invalido("ele usa uma extensão desconhecida"));
    }
    let alg = cabecalho_lido["alg"].as_str().ok_or_else(malformado)?;
    let kid = cabecalho_lido["kid"].as_str();
    const ACEITOS: &[&str] =
        &["RS256", "RS384", "RS512", "PS256", "PS384", "PS512", "ES256", "ES384", "EdDSA", "Ed25519"];
    if !ACEITOS.contains(&alg) {
        return Err(Falha::Invalido("o algoritmo da assinatura não é aceito"));
    }
    let candidatas: Vec<&Chave> =
        chaves.iter().filter(|c| c.serve(alg) && kid.is_none_or(|k| c.kid.as_deref() == Some(k))).collect();
    if candidatas.is_empty() {
        return Err(Falha::ChaveDesconhecida);
    }
    let mensagem = &token[..cabecalho.len() + 1 + dados.len()];
    let assinatura = B64.decode(assinatura).map_err(|_| malformado())?;
    if !candidatas.iter().any(|c| c.confere(alg, mensagem.as_bytes(), &assinatura)) {
        return Err(Falha::Invalido("a assinatura não confere"));
    }
    le(dados).filter(Value::is_object).ok_or_else(malformado)
}

fn confere_dados(dados: &Value, esperado: &Esperado<'_>) -> Result<(), &'static str> {
    if dados["iss"] != esperado.emissor {
        return Err("ele é de outro emissor");
    }
    let (para_nos, varios) = match &dados["aud"] {
        Value::String(a) => (a == esperado.cliente, false),
        Value::Array(l) => (l.iter().any(|a| a == esperado.cliente), l.len() > 1),
        _ => (false, false),
    };
    if !para_nos {
        return Err("ele foi feito para outro cliente");
    }
    match dados.get("azp") {
        Some(a) if a != esperado.cliente => return Err("ele foi pedido por outro cliente"),
        None if varios => return Err("ele é para vários clientes e não diz qual o pediu"),
        _ => {}
    }
    // Em segundos, com ou sem fração.
    let instante = |campo: &str| dados[campo].as_f64().filter(|v| v.is_finite()).map(|v| v as i64);
    if instante("exp").is_none_or(|exp| esperado.agora >= exp.saturating_add(FOLGA)) {
        return Err("ele venceu, ou não diz quando vence");
    }
    let no_futuro = |t: i64| t > esperado.agora.saturating_add(FOLGA);
    if instante("iat").is_none_or(no_futuro) || instante("nbf").is_some_and(no_futuro) {
        return Err("ele é de uma hora que ainda não chegou; confira os relógios dos dois servidores");
    }
    if dados["nonce"] != esperado.nonce {
        return Err("ele não é a resposta a esta tentativa");
    }
    if !dados["sub"].as_str().is_some_and(|s| !s.is_empty() && s.len() <= 255) {
        return Err("ele não diz de quem é");
    }
    Ok(())
}

#[cfg(test)]
mod tests;
