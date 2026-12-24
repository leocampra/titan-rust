//! Um provedor: a configuração, os endereços que ele publica, as chaves dele
//! e a troca do código pelo token.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64_COMUM;
use serde_json::Value;
use titan_rede::Corpo;
use tokio::sync::Mutex;

use crate::token::{Chave, Esperado, Falha};

/// Um `[web.oidc.NOME]` do `titan.toml`, como o servidor gerado o escreve.
#[derive(Clone, Copy, Debug)]
pub struct Declarado {
    pub nome: &'static str,
    pub emissor: Option<&'static str>,
    pub cliente: Option<&'static str>,
    pub escopos: &'static str,
}

/// O prazo de cada pedido ao provedor: a pessoa está esperando.
const PRAZO: Duration = Duration::from_secs(10);

/// Por quanto tempo valem os endereços e as chaves. Uma chave nova aparece
/// antes: o token com uma chave desconhecida faz ler a lista de novo.
const VALIDADE: Duration = Duration::from_secs(3600);

/// O maior documento que se lê do provedor.
const LIMITE: usize = 256 * 1024;

pub(crate) struct Provedor {
    pub nome: String,
    pub emissor: String,
    pub cliente: String,
    /// Sem ele, o cliente é público, e só o PKCE protege o código.
    segredo: Option<String>,
    pub escopos: String,
    sem_tls: bool,
    descoberta: Mutex<Option<(Instant, Arc<Descoberta>)>>,
    chaves: Mutex<Option<(Instant, Arc<Vec<Chave>>)>>,
}

/// O que interessa do `/.well-known/openid-configuration`.
pub(crate) struct Descoberta {
    pub autorizacao: String,
    token: String,
    chaves: String,
    /// O provedor aceita `client_secret_basic` (o padrão da norma).
    basic: bool,
}

impl Provedor {
    pub fn novo(d: &Declarado, ambiente: impl Fn(&str) -> Option<String>) -> Result<Provedor, String> {
        let prefixo = format!("TITAN_OIDC_{}", d.nome.to_ascii_uppercase());
        let le = |sufixo: &str| {
            ambiente(&format!("{prefixo}_{sufixo}")).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
        };
        let ou = |sufixo: &str, campo: &str, declarado: Option<&str>| {
            le(sufixo).or_else(|| declarado.map(str::to_string)).ok_or_else(|| {
                format!("falta o `{campo}` do provedor '{}': ponha-o em [web.oidc.{}] do titan.toml, ou em {prefixo}_{sufixo}.", d.nome, d.nome)
            })
        };
        let emissor = ou("EMISSOR", "emissor", d.emissor)?;
        let cliente = ou("CLIENTE", "cliente", d.cliente)?;
        let sem_tls = match le("SEM_TLS").as_deref() {
            None => false,
            Some("sim") => true,
            Some(_) => return Err(format!("{prefixo}_SEM_TLS só aceita 'sim'.")),
        };
        endereco_valido(&emissor, sem_tls)
            .and_then(|()| if emissor.contains(['?', '#']) { Err("tem uma query ou um fragmento".into()) } else { Ok(()) })
            .map_err(|e| {
                format!(
                    "o emissor do provedor '{}' ({}) {e}. Ele é um endereço como \
                     'https://conta.exemplo.com/realms/loja'; para falar sem TLS com um provedor de teste da \
                     rede local, {prefixo}_SEM_TLS=sim.",
                    d.nome,
                    crate::limpo(&emissor)
                )
            })?;
        if sem_tls && emissor.starts_with("http://") {
            crate::registra("aviso", d.nome, "o provedor fala sem TLS: quem está na rede lê o segredo e os tokens.");
        }
        Ok(Provedor {
            nome: d.nome.to_string(),
            emissor,
            cliente,
            segredo: le("SEGREDO"),
            escopos: d.escopos.to_string(),
            sem_tls,
            descoberta: Mutex::new(None),
            chaves: Mutex::new(None),
        })
    }

    async fn le_json(&self, url: &str) -> Result<Value, String> {
        let r = titan_rede::envia("GET", url, &[("accept", "application/json")], Corpo::Vazio, PRAZO).await?;
        let status = r.status;
        if status != 200 {
            return Err(format!("GET {url}: o provedor respondeu {status}."));
        }
        let corpo = r.bytes(LIMITE).await?;
        serde_json::from_slice(&corpo).map_err(|_| format!("GET {url}: a resposta não é JSON."))
    }

    /// Os endereços do provedor. Um pedido por vez: quem chega junto espera
    /// o primeiro.
    pub async fn descoberta(&self) -> Result<Arc<Descoberta>, String> {
        let mut guardada = self.descoberta.lock().await;
        if let Some((quando, d)) = guardada.as_ref()
            && quando.elapsed() < VALIDADE
        {
            return Ok(Arc::clone(d));
        }
        let url = format!("{}/.well-known/openid-configuration", self.emissor.trim_end_matches('/'));
        let doc = self.le_json(&url).await?;
        // Senão, um provedor falaria em nome de outro.
        if doc["issuer"] != self.emissor.as_str() {
            return Err(format!(
                "o provedor em {url} diz ser '{}', e o emissor configurado é '{}'; os dois precisam ser iguais.",
                crate::limpo(doc["issuer"].as_str().unwrap_or("nada")),
                self.emissor
            ));
        }
        let endereco = |campo: &str| -> Result<String, String> {
            let e = doc[campo].as_str().ok_or_else(|| format!("o provedor não publica o `{campo}`."))?;
            endereco_valido(e, self.sem_tls)
                .map_err(|m| format!("o `{campo}` do provedor ({}) {m}.", crate::limpo(e)))?;
            Ok(e.to_string())
        };
        let formas = doc["token_endpoint_auth_methods_supported"].as_array();
        let nova = Arc::new(Descoberta {
            autorizacao: endereco("authorization_endpoint")?,
            token: endereco("token_endpoint")?,
            chaves: endereco("jwks_uri")?,
            basic: formas.is_none_or(|f| f.iter().any(|m| m == "client_secret_basic")),
        });
        *guardada = Some((Instant::now(), Arc::clone(&nova)));
        Ok(nova)
    }

    /// As chaves do provedor; com `de_novo`, sem usar as guardadas.
    async fn chaves(&self, de_novo: bool) -> Result<Arc<Vec<Chave>>, String> {
        let descoberta = self.descoberta().await?;
        let mut guardadas = self.chaves.lock().await;
        if let Some((quando, c)) = guardadas.as_ref()
            && !de_novo
            && quando.elapsed() < VALIDADE
        {
            return Ok(Arc::clone(c));
        }
        let doc = self.le_json(&descoberta.chaves).await?;
        let lista = doc["keys"].as_array().ok_or_else(|| "o provedor não publica as chaves.".to_string())?;
        // Uma chave de um tipo que não se usa (a de cifrar, por exemplo) não
        // impede as outras.
        let novas = Arc::new(lista.iter().filter_map(Chave::de_jwk).collect::<Vec<_>>());
        *guardadas = Some((Instant::now(), Arc::clone(&novas)));
        Ok(novas)
    }

    /// Troca o código pelo token de identidade; `None` se o código venceu ou
    /// já foi usado.
    pub async fn troca(&self, codigo: &str, volta: &str, verificador: &str) -> Result<Option<String>, String> {
        let descoberta = self.descoberta().await?;
        let mut campos = vec![
            ("grant_type", "authorization_code"),
            ("code", codigo),
            ("redirect_uri", volta),
            ("code_verifier", verificador),
        ];
        let mut autorizacao = None;
        match &self.segredo {
            Some(segredo) if descoberta.basic => {
                // RFC 6749, 2.3.1: os dois codificados antes do Basic.
                let par = format!("{}:{}", codificado(&self.cliente), codificado(segredo));
                autorizacao = Some(format!("Basic {}", B64_COMUM.encode(par)));
            }
            Some(segredo) => campos.extend([("client_id", self.cliente.as_str()), ("client_secret", segredo)]),
            None => campos.push(("client_id", &self.cliente)),
        }
        let corpo = form_urlencoded::Serializer::new(String::new()).extend_pairs(&campos).finish();
        let mut cabecalhos = vec![("content-type", "application/x-www-form-urlencoded"), ("accept", "application/json")];
        if let Some(a) = &autorizacao {
            cabecalhos.push(("authorization", a));
        }
        let corpo = Corpo::Bytes(corpo.into());
        let r = titan_rede::envia("POST", &descoberta.token, &cabecalhos, corpo, PRAZO).await?;
        let status = r.status;
        let doc: Value = serde_json::from_slice(&r.bytes(LIMITE).await?).unwrap_or(Value::Null);
        if status != 200 {
            let erro = doc["error"].as_str().unwrap_or("");
            if erro == "invalid_grant" {
                return Ok(None);
            }
            let dica = if erro == "invalid_client" || status == 401 {
                format!(
                    " Confira o `cliente` e o TITAN_OIDC_{}_SEGREDO.",
                    self.nome.to_ascii_uppercase()
                )
            } else {
                String::new()
            };
            return Err(format!(
                "o provedor '{}' recusou a troca do código ({status} {} {}).{dica}",
                self.nome,
                crate::limpo(erro),
                crate::limpo(doc["error_description"].as_str().unwrap_or(""))
            ));
        }
        let id_token = doc["id_token"].as_str().ok_or_else(|| {
            format!("o provedor '{}' não mandou o token de identidade; o escopo 'openid' é obrigatório.", self.nome)
        })?;
        Ok(Some(id_token.to_string()))
    }

    /// O que o token diz, depois de conferido.
    pub async fn confere(&self, id_token: &str, nonce: &str) -> Result<Value, String> {
        let esperado = Esperado { emissor: &self.emissor, cliente: &self.cliente, nonce, agora: crate::agora() };
        let primeiras = self.chaves(false).await?;
        let resultado = match crate::token::confere(id_token, &primeiras, &esperado) {
            // O provedor pode ter trocado de chave há pouco.
            Err(Falha::ChaveDesconhecida) => {
                let novas = self.chaves(true).await?;
                crate::token::confere(id_token, &novas, &esperado)
            }
            outro => outro,
        };
        resultado.map_err(|f| format!("o token do provedor '{}' não vale: {f}.", self.nome))
    }
}

fn codificado(texto: &str) -> String {
    form_urlencoded::byte_serialize(texto.as_bytes()).collect()
}

/// `https`, ou `http` para a própria máquina (ou com o `SEM_TLS`).
fn endereco_valido(url: &str, sem_tls: bool) -> Result<(), String> {
    let uri: titan_rede::http::Uri = url.parse().map_err(|_| "não é um endereço".to_string())?;
    let (Some(esquema), Some(autoridade)) = (uri.scheme_str(), uri.authority()) else {
        return Err("não é um endereço inteiro".to_string());
    };
    if autoridade.as_str().contains('@') {
        return Err("leva um usuário".to_string());
    }
    let local = matches!(autoridade.host(), "localhost" | "127.0.0.1" | "[::1]");
    match esquema {
        "https" => Ok(()),
        "http" if local || sem_tls => Ok(()),
        "http" => Err("não usa HTTPS".to_string()),
        _ => Err("não é um endereço da web".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOJA: Declarado = Declarado {
        nome: "loja",
        emissor: Some("https://conta.exemplo.com/realms/loja"),
        cliente: Some("site"),
        escopos: "openid email",
    };

    #[test]
    fn a_configuracao_vem_do_toml_e_do_ambiente() {
        let p = Provedor::novo(&LOJA, |_| None).expect("só o titan.toml");
        assert_eq!((p.emissor.as_str(), p.cliente.as_str(), p.segredo), ("https://conta.exemplo.com/realms/loja", "site", None));
        let p = Provedor::novo(&LOJA, |n| match n {
            "TITAN_OIDC_LOJA_EMISSOR" => Some("http://127.0.0.1:8080/realms/teste".into()),
            "TITAN_OIDC_LOJA_CLIENTE" => Some(" outro ".into()),
            "TITAN_OIDC_LOJA_SEGREDO" => Some("s3gredo".into()),
            _ => None,
        })
        .expect("o ambiente vale mais");
        assert_eq!(
            (p.emissor.as_str(), p.cliente.as_str(), p.segredo.as_deref()),
            ("http://127.0.0.1:8080/realms/teste", "outro", Some("s3gredo"))
        );
        let sem_cliente = Declarado { cliente: None, ..LOJA };
        let erro = Provedor::novo(&sem_cliente, |_| None).err().expect("falta");
        assert_eq!(
            erro,
            "falta o `cliente` do provedor 'loja': ponha-o em [web.oidc.loja] do titan.toml, ou em TITAN_OIDC_LOJA_CLIENTE."
        );
        let na_rede = |sem_tls: Option<&'static str>| {
            Provedor::novo(&LOJA, move |n| match n {
                "TITAN_OIDC_LOJA_EMISSOR" => Some("http://conta.local/realms/x".into()),
                "TITAN_OIDC_LOJA_SEM_TLS" => sem_tls.map(str::to_string),
                _ => None,
            })
            .map(|_| ())
        };
        assert!(na_rede(None).expect_err("sem TLS").contains("não usa HTTPS"));
        assert!(na_rede(Some("true")).expect_err("só 'sim'").contains("SEM_TLS só aceita 'sim'"));
        assert_eq!(na_rede(Some("sim")), Ok(()));
    }

    #[test]
    fn o_endereco_do_provedor() {
        for bom in ["https://accounts.google.com", "http://localhost:8080/x", "http://[::1]:9/x", "https://a.b/c?d=e"] {
            assert_eq!(endereco_valido(bom, false), Ok(()), "{bom}");
        }
        for ruim in ["accounts.google.com", "/x", "ftp://a.b", "http://a.b", "https://ana:x@a.b", "http://localhost.a.b", "javascript:alert(1)", ""] {
            assert!(endereco_valido(ruim, false).is_err(), "{ruim}");
        }
    }
}
