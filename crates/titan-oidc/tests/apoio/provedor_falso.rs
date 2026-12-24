//! Um provedor OpenID Connect de mentira, para os testes (T185): os
//! endereços publicados, as chaves (geradas na hora), a troca do código com
//! o PKCE e o segredo conferidos, e o token assinado. Só a biblioteca padrão,
//! o `ring` e o `serde_json`: o teste de integração do `titanc` também o usa.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD as B64};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use serde_json::{Value, json};

/// O que muda o token antes de assinar.
type Ajuste = Box<dyn Fn(&mut Value) + Send>;

/// O que uma ida ao provedor deixou, esperando a troca do código.
struct Ida {
    volta: String,
    nonce: String,
    desafio: String,
}

pub struct Estado {
    chave: (String, EcdsaKeyPair),
    idas: HashMap<String, Ida>,
    pub cliente: String,
    /// Sem ele, o cliente é público.
    pub segredo: Option<String>,
    /// `client_secret_basic` ou `client_secret_post`.
    pub forma: &'static str,
    pub ajuste: Ajuste,
    /// Os pedidos que chegaram, como `GET /chaves`.
    pub pedidos: Vec<String>,
}

pub struct ProvedorFalso {
    pub emissor: String,
    estado: Arc<Mutex<Estado>>,
}

fn chave_nova(kid: &str) -> (String, EcdsaKeyPair) {
    let sorte = SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &sorte).expect("gera a chave");
    let par = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &sorte).expect("lê a chave");
    (kid.to_string(), par)
}

/// Os campos de uma query ou de um formulário.
fn campos(texto: &str) -> HashMap<String, String> {
    form_urlencoded::parse(texto.as_bytes()).into_owned().collect()
}

pub fn agora() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("depois de 1970").as_secs() as i64
}

impl Estado {
    /// A chave pública, como o provedor a publica.
    pub fn jwks(&self) -> Value {
        let ponto = self.chave.1.public_key().as_ref();
        let (x, y) = ponto[1..].split_at(32);
        json!({"keys": [
            // A de cifrar, que não serve para conferir nada.
            {"kty": "RSA", "use": "enc", "kid": "cifra", "n": "AQAB", "e": "AQAB"},
            {"kty": "EC", "crv": "P-256", "use": "sig", "alg": "ES256", "kid": self.chave.0, "x": B64.encode(x), "y": B64.encode(y)},
        ]})
    }

    pub fn assina(&self, cabecalho: &Value, dados: &Value) -> String {
        let mensagem = format!("{}.{}", B64.encode(cabecalho.to_string()), B64.encode(dados.to_string()));
        let assinatura = self.chave.1.sign(&SystemRandom::new(), mensagem.as_bytes()).expect("assina");
        format!("{mensagem}.{}", B64.encode(assinatura))
    }

    pub fn token(&self, emissor: &str, nonce: &str) -> String {
        let mut dados = json!({
            "iss": emissor, "aud": self.cliente, "sub": "pessoa-1", "nonce": nonce,
            "iat": agora(), "exp": agora() + 300,
            "email": "ana@exemplo.com", "email_verified": true, "name": "Ana", "grupos": ["vendas"],
        });
        (self.ajuste)(&mut dados);
        self.assina(&json!({"alg": "ES256", "kid": self.chave.0}), &dados)
    }

    /// O provedor passa a assinar com outra chave.
    pub fn troca_de_chave(&mut self, kid: &str) {
        self.chave = chave_nova(kid);
    }

    fn responde(&mut self, emissor: &str, pedido: &str, corpo: &str) -> (u16, Value) {
        let linha = pedido.lines().next().unwrap_or_default();
        let (metodo, caminho) = linha.rsplit_once(' ').and_then(|(l, _)| l.split_once(' ')).unwrap_or_default();
        let caminho = caminho.strip_prefix("/realms/loja").unwrap_or(caminho);
        self.pedidos.push(format!("{metodo} {caminho}"));
        match (metodo, caminho) {
            ("GET", "/.well-known/openid-configuration") => (
                200,
                json!({
                    "issuer": emissor,
                    "authorization_endpoint": format!("{emissor}/autoriza"),
                    "token_endpoint": format!("{emissor}/token"),
                    "jwks_uri": format!("{emissor}/chaves"),
                    "token_endpoint_auth_methods_supported": [self.forma],
                }),
            ),
            ("GET", "/chaves") => (200, self.jwks()),
            ("POST", "/token") => self.troca(emissor, pedido, &campos(corpo)),
            _ => (404, json!({"error": "not_found"})),
        }
    }

    fn troca(&mut self, emissor: &str, pedido: &str, c: &HashMap<String, String>) -> (u16, Value) {
        let vazio = String::new();
        let v = |nome: &str| c.get(nome).unwrap_or(&vazio).as_str();
        let basic = pedido.lines().find_map(|l| {
            let (nome, valor) = l.split_once(": ")?;
            nome.eq_ignore_ascii_case("authorization").then(|| valor.strip_prefix("Basic ")).flatten()
        });
        let certo = match (&self.segredo, self.forma, basic) {
            (None, _, None) => v("client_id") == self.cliente && !c.contains_key("client_secret"),
            (Some(s), "client_secret_basic", Some(b)) => {
                let par = String::from_utf8(STANDARD.decode(b).expect("base64")).expect("texto");
                let (id, segredo) = par.split_once(':').expect("par");
                let le = |t: &str| campos(&format!("x={t}"))["x"].clone();
                le(id) == self.cliente && le(segredo) == *s && !c.contains_key("client_secret")
            }
            (Some(s), "client_secret_post", None) => v("client_id") == self.cliente && v("client_secret") == s,
            _ => false,
        };
        if !certo {
            return (401, json!({"error": "invalid_client", "error_description": "cliente ou segredo errado"}));
        }
        // O código vale uma vez.
        let Some(ida) = self.idas.remove(v("code")) else {
            return (400, json!({"error": "invalid_grant"}));
        };
        let desafio = B64.encode(ring::digest::digest(&ring::digest::SHA256, v("code_verifier").as_bytes()));
        if v("grant_type") != "authorization_code" || ida.volta != v("redirect_uri") || ida.desafio != desafio {
            return (400, json!({"error": "invalid_request", "error_description": "a volta ou o PKCE não confere"}));
        }
        (200, json!({"access_token": "nao-usado", "token_type": "Bearer", "id_token": self.token(emissor, &ida.nonce)}))
    }
}

impl ProvedorFalso {
    pub fn sobe() -> ProvedorFalso {
        let porta = TcpListener::bind("127.0.0.1:0").expect("porta");
        let emissor = format!("http://{}/realms/loja", porta.local_addr().expect("endereço"));
        let estado = Arc::new(Mutex::new(Estado {
            chave: chave_nova("k1"),
            idas: HashMap::new(),
            cliente: "site".to_string(),
            segredo: Some("s3gr: do+%/é".to_string()),
            forma: "client_secret_basic",
            ajuste: Box::new(|_| {}),
            pedidos: Vec::new(),
        }));
        let (dele, nome) = (Arc::clone(&estado), emissor.clone());
        std::thread::spawn(move || {
            for conexao in porta.incoming().flatten() {
                atende(conexao, |pedido, corpo| dele.lock().expect("estado").responde(&nome, pedido, corpo));
            }
        });
        ProvedorFalso { emissor, estado }
    }

    pub fn estado(&self) -> MutexGuard<'_, Estado> {
        self.estado.lock().expect("estado")
    }

    /// A página de entrada do provedor: a pessoa entra na hora. Recebe o
    /// endereço para onde o programa mandou, e devolve o da volta.
    pub fn entra(&self, endereco: &str) -> String {
        let query = endereco.strip_prefix(&format!("{}/autoriza?", self.emissor)).expect("o endereço do provedor");
        let c = campos(query);
        let mut estado = self.estado();
        assert_eq!((c["response_type"].as_str(), c["code_challenge_method"].as_str()), ("code", "S256"));
        assert_eq!(c["client_id"], estado.cliente);
        assert!(c["scope"].split(' ').any(|e| e == "openid"), "{c:?}");
        let codigo = format!("codigo-{}", B64.encode(&c["state"].as_bytes()[..12]));
        estado.idas.insert(
            codigo.clone(),
            Ida { volta: c["redirect_uri"].clone(), nonce: c["nonce"].clone(), desafio: c["code_challenge"].clone() },
        );
        let volta: String = form_urlencoded::Serializer::new(String::new())
            .append_pair("code", &codigo)
            .append_pair("state", &c["state"])
            .append_pair("iss", &self.emissor)
            .finish();
        format!("{}?{volta}", c["redirect_uri"])
    }
}

/// Um pedido por conexão.
fn atende(mut conexao: TcpStream, responde: impl FnOnce(&str, &str) -> (u16, Value)) {
    let mut recebido = Vec::new();
    let mut espaco = [0u8; 4096];
    let (cabeca, corpo) = loop {
        let n = conexao.read(&mut espaco).unwrap_or(0);
        recebido.extend_from_slice(&espaco[..n]);
        let texto = String::from_utf8_lossy(&recebido).into_owned();
        let Some((cabeca, corpo)) = texto.split_once("\r\n\r\n") else {
            if n == 0 {
                return;
            }
            continue;
        };
        let tamanho = cabeca
            .lines()
            .filter_map(|l| l.split_once(": "))
            .find(|(n, _)| n.eq_ignore_ascii_case("content-length"))
            .map_or(0, |(_, v)| v.trim().parse::<usize>().expect("tamanho"));
        if n == 0 || corpo.len() >= tamanho {
            break (cabeca.to_string(), corpo.to_string());
        }
    };
    let (status, corpo) = responde(&cabeca, &corpo);
    let corpo = corpo.to_string();
    let _ = write!(
        conexao,
        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{corpo}",
        corpo.len()
    );
}
