//! A capability `oidc` (Titan Web, T185): entrar com a conta de um provedor
//! OpenID Connect (Keycloak, Google, Entra ID e outros).
//!
//! ```lua
//! rotas web
//!     get "/entrar/empresa" -> contas.vai
//!     -- Um GET que grava (a pessoa nova); quem o protege é o `state`.
//!     get "/entrar/volta" -> contas.volta permite escrita
//! end
//!
//! function vai(): web.Resposta
//!     return oidc.inicia("empresa", rota("contas.volta"))
//! end
//!
//! function volta(req: web.Requisicao): web.Resposta
//!     local i? = oidc.conclui(req)
//!     if i ~= nil then
//!         -- `i.provedor` e `i.assunto` identificam a pessoa para sempre.
//!         ...
//!     end
//!     sessao.avisa("Não deu para entrar. Tente de novo.")
//!     return web.redireciona("/entrar")
//! end
//! ```
//!
//! O provedor fica no `titan.toml`, em `[web.oidc.empresa]` (`emissor`,
//! `cliente` e `escopos`), e o que muda de um ambiente para outro, no
//! ambiente: `TITAN_OIDC_EMPRESA_EMISSOR`, `TITAN_OIDC_EMPRESA_CLIENTE` e
//! `TITAN_OIDC_EMPRESA_SEGREDO`, que só pode estar nele.
//!
//! É o fluxo do código de autorização, com o que a RFC 9700 pede:
//!
//! - `state`, `nonce` e PKCE (S256), tirados de um segredo por tentativa que
//!   espera na sessão, vale 10 minutos e se usa uma vez;
//! - o token só vale com a assinatura de uma chave do provedor, num
//!   algoritmo assimétrico da lista, e com o emissor, o cliente, a validade e
//!   o `nonce` conferidos;
//! - o provedor da volta é o da ida: a resposta de um não serve à tentativa
//!   de outro.
//!
//! O cliente HTTP só fala com o emissor configurado e com os endereços que
//! ele publica, por HTTPS. O token, o código e o segredo nunca vão ao log.

mod provedor;
mod token;

use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use titan_runtime::Erro;
use titan_web::{Requisicao, Resposta, sessao};

pub use provedor::Declarado;
use provedor::Provedor;

/// O record `oidc.Identidade`: quem a pessoa é, segundo o provedor.
#[derive(Clone, Debug, PartialEq)]
pub struct Identidade {
    /// O nome em `[web.oidc.NOME]`.
    pub provedor: String,
    /// O `sub`: o código da pessoa no provedor, que não muda. É ele, com o
    /// provedor, que liga a pessoa ao usuário do programa.
    pub assunto: String,
    pub email: Option<String>,
    /// O provedor conferiu que o e-mail é da pessoa. Sem isso, o e-mail é só
    /// o que ela digitou lá.
    pub email_confirmado: bool,
    pub nome: Option<String>,
    /// Tudo o que o token diz, em JSON, para o que é próprio do provedor (os
    /// grupos, por exemplo): `json.decodifica(i.dados) as MeusDados`.
    pub dados: String,
}

/// Quanto a pessoa tem para entrar no provedor e voltar.
const PRAZO_DA_TENTATIVA: Duration = Duration::from_secs(600);

/// Onde a tentativa espera, na sessão. Com `_`, para não ser uma chave do
/// programa.
const NA_SESSAO: &str = "_oidc";

static PROVEDORES: OnceLock<Vec<Provedor>> = OnceLock::new();

/// O servidor gerado chama isto ao subir, com os provedores do `titan.toml`.
/// Confere a configuração e não fala com o provedor: ele fora do ar não
/// impede o programa de subir.
pub fn prepara(declarados: &[Declarado]) -> Result<(), String> {
    let provedores = declarados
        .iter()
        .map(|d| Provedor::novo(d, |nome| std::env::var(nome).ok()))
        .collect::<Result<Vec<_>, _>>()?;
    titan_web::confere_url()?;
    let _ = PROVEDORES.set(provedores);
    Ok(())
}

fn acha(nome: &str) -> Result<&'static Provedor, String> {
    let todos = PROVEDORES.get().map(Vec::as_slice).unwrap_or_default();
    todos.iter().find(|p| p.nome == nome).ok_or_else(|| {
        format!("o provedor '{nome}' não está no titan.toml: declare a seção [web.oidc.{nome}].")
    })
}

pub(crate) fn agora() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Uma linha no log do servidor, no formato das outras.
pub(crate) fn registra(nivel: &str, provedor: &str, mensagem: &str) {
    eprintln!("{}", serde_json::json!({ "nivel": nivel, "oidc": provedor, "mensagem": mensagem }));
}

// ---- A tentativa ---------------------------------------------------------

/// O que espera na sessão enquanto a pessoa está no provedor. O `state`, o
/// `nonce` e o verificador do PKCE saem do mesmo segredo, por HMAC: um não
/// diz os outros, e o cookie leva um valor só.
struct Tentativa {
    provedor: String,
    expira: i64,
    segredo: String,
    volta: String,
}

impl Tentativa {
    fn nova(provedor: &str, volta: &str, agora: i64) -> Result<Tentativa, String> {
        let mut bytes = [0u8; 32];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
            .map_err(|_| "o sistema não deu números aleatórios.".to_string())?;
        Ok(Tentativa {
            provedor: provedor.to_string(),
            expira: agora + PRAZO_DA_TENTATIVA.as_secs() as i64,
            segredo: B64.encode(bytes),
            volta: volta.to_string(),
        })
    }

    fn para_a_sessao(&self) -> String {
        format!("{} {} {} {}", self.provedor, self.expira, self.segredo, self.volta)
    }

    fn da_sessao(texto: &str) -> Option<Tentativa> {
        let mut partes = texto.splitn(4, ' ');
        Some(Tentativa {
            provedor: partes.next()?.to_string(),
            expira: partes.next()?.parse().ok()?,
            segredo: partes.next()?.to_string(),
            volta: partes.next()?.to_string(),
        })
    }

    fn deriva(&self, para: &str) -> String {
        let chave = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, self.segredo.as_bytes());
        B64.encode(ring::hmac::sign(&chave, para.as_bytes()))
    }

    fn state(&self) -> String {
        self.deriva("state")
    }

    fn nonce(&self) -> String {
        self.deriva("nonce")
    }

    fn verificador(&self) -> String {
        self.deriva("pkce")
    }

    fn desafio(&self) -> String {
        B64.encode(ring::digest::digest(&ring::digest::SHA256, self.verificador().as_bytes()))
    }

    /// O `state` da volta é o desta tentativa, comparado em tempo constante.
    fn e_desta(&self, state: &str) -> bool {
        let chave = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, self.segredo.as_bytes());
        B64.decode(state).is_ok_and(|s| ring::hmac::verify(&chave, b"state", &s).is_ok())
    }
}

// ---- A capability ----------------------------------------------------------

/// `oidc.inicia(provedor, volta)`: manda a pessoa ao provedor. `volta` é o
/// caminho da rota que chama o `oidc.conclui`, e o endereço inteiro dela
/// (com o do `TITAN_URL`) precisa estar cadastrado no provedor.
///
/// Uma tentativa nova toma o lugar da anterior.
pub async fn inicia(provedor: &str, volta: &str) -> Result<Resposta, Erro> {
    let falha = |e: String| Erro::novo(format!("oidc.inicia: {e}"));
    let provedor = acha(provedor).map_err(falha)?;
    let descoberta = provedor.descoberta().await.map_err(falha)?;
    let tentativa = Tentativa::nova(&provedor.nome, volta, agora()).map_err(falha)?;
    let mut campos = form_urlencoded::Serializer::new(String::new());
    campos
        .append_pair("response_type", "code")
        .append_pair("client_id", &provedor.cliente)
        .append_pair("redirect_uri", &titan_web::url(volta))
        .append_pair("scope", &provedor.escopos)
        .append_pair("state", &tentativa.state())
        .append_pair("nonce", &tentativa.nonce())
        .append_pair("code_challenge", &tentativa.desafio())
        .append_pair("code_challenge_method", "S256")
        // T184: a página do provedor na língua desta.
        .append_pair("ui_locales", titan_web::idioma::atual());
    let separador = if descoberta.autorizacao.contains('?') { '&' } else { '?' };
    let endereco = format!("{}{separador}{}", descoberta.autorizacao, campos.finish());
    sessao::define(NA_SESSAO, &tentativa.para_a_sessao());
    Ok(titan_web::redireciona(&endereco))
}

/// `oidc.conclui(req)`: quem entrou, ou `nil` quando a pessoa desistiu, a
/// tentativa venceu ou a volta não é desta sessão — é só tentar de novo, e o
/// motivo fica no log. O provedor que não responde, a configuração que ele
/// recusa e o token que não confere são erro.
///
/// A tentativa sai da sessão em qualquer caso: a mesma volta não serve duas
/// vezes.
pub async fn conclui(req: &mut Requisicao) -> Result<Option<Identidade>, Erro> {
    let falha = |e: String| Erro::novo(format!("oidc.conclui: {e}"));
    let guardada = sessao::le(NA_SESSAO);
    if guardada.is_some() {
        sessao::remove(NA_SESSAO);
    }
    let Some(tentativa) = guardada.as_deref().and_then(Tentativa::da_sessao) else {
        registra("info", "", "a volta do provedor sem uma tentativa nesta sessão");
        return Ok(None);
    };
    let desiste = |motivo: &str| {
        registra("info", &tentativa.provedor, motivo);
        Ok(None)
    };
    if !titan_web::req_query(req, "state").is_some_and(|s| tentativa.e_desta(&s)) {
        return desiste("a volta do provedor não é da tentativa desta sessão");
    }
    if agora() >= tentativa.expira {
        return desiste("a tentativa venceu antes da volta");
    }
    let provedor = acha(&tentativa.provedor).map_err(falha)?;
    // RFC 9207: o provedor diz quem respondeu.
    if let Some(iss) = titan_web::req_query(req, "iss")
        && iss != provedor.emissor
    {
        return Err(falha(format!("a volta diz ser de outro emissor ({}).", limpo(&iss))));
    }
    if let Some(erro) = titan_web::req_query(req, "error") {
        return desiste(&format!("o provedor não deixou entrar: {}", limpo(&erro)));
    }
    let Some(codigo) = titan_web::req_query(req, "code").filter(|c| !c.is_empty()) else {
        return desiste("a volta do provedor sem o código");
    };
    let volta = titan_web::url(&tentativa.volta);
    let Some(id_token) = provedor.troca(&codigo, &volta, &tentativa.verificador()).await.map_err(falha)? else {
        return desiste("o código venceu ou já foi usado");
    };
    let dados = provedor.confere(&id_token, &tentativa.nonce()).await.map_err(falha)?;
    Ok(Some(identidade(&provedor.nome, &dados)))
}

fn identidade(provedor: &str, dados: &serde_json::Value) -> Identidade {
    let texto = |campo: &str| dados[campo].as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
    Identidade {
        provedor: provedor.to_string(),
        assunto: dados["sub"].as_str().unwrap_or_default().to_string(),
        email: texto("email"),
        // Há provedor que manda o booleano como texto.
        email_confirmado: dados["email_verified"] == true || dados["email_verified"] == "true",
        nome: texto("name").or_else(|| texto("preferred_username")),
        dados: dados.to_string(),
    }
}

/// Um texto de fora, para uma mensagem: curto e numa linha.
pub(crate) fn limpo(texto: &str) -> String {
    texto.chars().filter(|c| !c.is_control()).take(200).collect()
}

#[cfg(test)]
mod tests;
