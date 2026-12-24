//! A rede do lado do servidor (Titan Web, Fatia 6): o TLS e um cliente HTTP
//! pequeno, para o que o framework fala com outros serviços — o S3 do
//! armazenamento (T176), o SMTP (T177) e o provedor OIDC (T185).
//!
//! Não é uma capability: um programa Titan não faz requisição HTTP livre
//! (ASVS V5.2.6, SSRF). Cada uso fala só com o endereço que a configuração
//! do servidor diz.
//!
//! O que o cliente faz de propósito:
//!
//! - **não segue redirecionamento**: a resposta 3xx volta como veio, e quem
//!   chama decide;
//! - **tem prazo** para a resposta começar e teto para o corpo lido inteiro;
//! - **confere o certificado**, com as raízes do sistema e as do Mozilla.

use std::pin::Pin;
use std::sync::{Arc, LazyLock};
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::BodyExt;
use hyper::body::{Body, Frame, Incoming, SizeHint};
pub use hyper::http;
use tokio::io::{AsyncRead, ReadBuf};

/// O prazo padrão até o começo da resposta.
pub const PRAZO: Duration = Duration::from_secs(30);

/// A configuração do TLS: as raízes do sistema (`SSL_CERT_FILE` e
/// `SSL_CERT_DIR` valem) e as do Mozilla, para uma imagem sem as dela.
pub fn tls() -> Arc<rustls::ClientConfig> {
    static TLS: LazyLock<Arc<rustls::ClientConfig>> = LazyLock::new(|| {
        let mut raizes = rustls::RootCertStore::empty();
        raizes.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        for certificado in raizes_do_sistema() {
            // Um certificado do sistema que não se lê não impede os outros.
            let _ = raizes.add(certificado.into());
        }
        // O rustls 0.23.48 desaconselha o ring porque ele não tem a troca de
        // chaves pós-quântica. O aws-lc-rs, que tem, pede um compilador C e o
        // CMake a quem constrói o programa; o `titan-db` usa o mesmo ring.
        #[allow(deprecated)]
        let provedor = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provedor)
            .with_safe_default_protocol_versions()
            .expect("o ring conhece o TLS 1.2 e o 1.3")
            .with_root_certificates(raizes)
            .with_no_client_auth();
        Arc::new(config)
    });
    Arc::clone(&TLS)
}

/// Os certificados das CAs do sistema, em DER, para quem monta o próprio TLS
/// (o e-mail).
pub fn raizes_do_sistema() -> Vec<Vec<u8>> {
    rustls_native_certs::load_native_certs().certs.into_iter().map(|c| c.to_vec()).collect()
}

/// O corpo de um pedido.
pub enum Corpo {
    Vazio,
    Bytes(Bytes),
    /// Um arquivo enviado em pedaços, com o tamanho que ele tem (o
    /// `Content-Length`).
    Arquivo { arquivo: tokio::fs::File, tamanho: u64 },
}

const PEDACO: usize = 64 * 1024;

impl Body for Corpo {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, std::io::Error>>> {
        match self.get_mut() {
            Corpo::Vazio => Poll::Ready(None),
            eu @ Corpo::Bytes(_) => {
                let Corpo::Bytes(b) = std::mem::replace(eu, Corpo::Vazio) else {
                    unreachable!("conferido no braço")
                };
                Poll::Ready((!b.is_empty()).then(|| Ok(Frame::data(b))))
            }
            Corpo::Arquivo { arquivo, tamanho } => {
                if *tamanho == 0 {
                    return Poll::Ready(None);
                }
                let mut espaco = vec![0u8; PEDACO.min(usize::try_from(*tamanho).unwrap_or(PEDACO))];
                let mut lido = ReadBuf::new(&mut espaco);
                match Pin::new(arquivo).poll_read(cx, &mut lido) {
                    Poll::Pending => Poll::Pending,
                    Poll::Ready(Err(e)) => Poll::Ready(Some(Err(e))),
                    Poll::Ready(Ok(())) => {
                        let n = lido.filled().len();
                        if n == 0 {
                            return Poll::Ready(Some(Err(std::io::Error::new(
                                std::io::ErrorKind::UnexpectedEof,
                                "o arquivo encolheu durante o envio",
                            ))));
                        }
                        espaco.truncate(n);
                        *tamanho -= n as u64;
                        Poll::Ready(Some(Ok(Frame::data(Bytes::from(espaco)))))
                    }
                }
            }
        }
    }

    fn is_end_stream(&self) -> bool {
        self.size_hint().exact() == Some(0)
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(match self {
            Corpo::Vazio => 0,
            Corpo::Bytes(b) => b.len() as u64,
            Corpo::Arquivo { tamanho, .. } => *tamanho,
        })
    }
}

/// A resposta: o status, os cabeçalhos e o corpo, que ainda está chegando.
pub struct Resposta {
    pub status: u16,
    pub cabecalhos: http::HeaderMap,
    corpo: Incoming,
}

impl Resposta {
    pub fn cabecalho(&self, nome: &str) -> Option<&str> {
        self.cabecalhos.get(nome)?.to_str().ok()
    }

    /// O corpo inteiro, até `limite` bytes.
    pub async fn bytes(self, limite: usize) -> Result<Vec<u8>, String> {
        let junto = http_body_util::Limited::new(self.corpo, limite)
            .collect()
            .await
            .map_err(|e| format!("a resposta não chegou inteira: {e}"))?;
        Ok(junto.to_bytes().to_vec())
    }

    /// O corpo em pedaços, para repassar.
    pub fn em_pedacos(self) -> Incoming {
        self.corpo
    }
}

type Cliente = hyper_util::client::legacy::Client<
    hyper_rustls::HttpsConnector<hyper_util::client::legacy::connect::HttpConnector>,
    Corpo,
>;

thread_local! {
    // Um cliente por executor (ver `cliente`).
    static CLIENTES: std::cell::RefCell<Vec<(tokio::runtime::Id, Cliente)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// O cliente da thread para o executor atual. As conexões abertas de um
/// `hyper` pertencem ao executor em que nasceram: um cliente do processo
/// inteiro falharia no segundo executor (os testes, `./app semear`).
fn cliente() -> Cliente {
    let executor = tokio::runtime::Handle::current().id();
    CLIENTES.with(|todos| {
        let mut todos = todos.borrow_mut();
        if let Some((_, c)) = todos.iter().find(|(id, _)| *id == executor) {
            return c.clone();
        }
        let conector = hyper_rustls::HttpsConnectorBuilder::new()
            .with_tls_config((*tls()).clone())
            .https_or_http()
            .enable_http1()
            .build();
        let novo = hyper_util::client::legacy::Client::builder(hyper_util::rt::TokioExecutor::new())
            .pool_idle_timeout(Duration::from_secs(30))
            .pool_timer(hyper_util::rt::TokioTimer::new())
            .build(conector);
        todos.clear();
        todos.push((executor, novo.clone()));
        novo
    })
}

/// Envia um pedido e espera o começo da resposta por até `prazo`. O erro é a
/// mensagem para o log: sem os cabeçalhos, que podem levar segredo.
pub async fn envia(
    metodo: &str,
    url: &str,
    cabecalhos: &[(&str, &str)],
    corpo: Corpo,
    prazo: Duration,
) -> Result<Resposta, String> {
    let mut pedido = http::Request::builder().method(metodo).uri(url);
    for (nome, valor) in cabecalhos {
        pedido = pedido.header(*nome, *valor);
    }
    let pedido = pedido.body(corpo).map_err(|e| format!("o pedido {metodo} {url} é inválido: {e}"))?;
    let resposta = tokio::time::timeout(prazo, cliente().request(pedido))
        .await
        .map_err(|_| format!("{metodo} {url}: sem resposta em {} s", prazo.as_secs()))?
        .map_err(|e| format!("{metodo} {url}: {}", com_as_causas(&e)))?;
    let (partes, corpo) = resposta.into_parts();
    Ok(Resposta { status: partes.status.as_u16(), cabecalhos: partes.headers, corpo })
}

/// O erro com as causas dele: o do hyper sozinho só diz "client error".
fn com_as_causas(e: &dyn std::error::Error) -> String {
    let mut texto = e.to_string();
    let mut causa = e.source();
    while let Some(c) = causa {
        texto.push_str(&format!(": {c}"));
        causa = c.source();
    }
    texto
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Um servidor que atende uma conexão: guarda o que recebeu (até o fim
    /// do corpo de `tamanho` bytes) e responde `resposta`.
    async fn servidor(resposta: &'static str, tamanho: usize) -> (String, tokio::task::JoinHandle<Vec<u8>>) {
        let porta = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("porta");
        let url = format!("http://{}", porta.local_addr().expect("endereço"));
        let tarefa = tokio::spawn(async move {
            let (mut c, _) = porta.accept().await.expect("conexão");
            let mut recebido = Vec::new();
            let mut espaco = [0u8; 4096];
            loop {
                let n = c.read(&mut espaco).await.expect("lê");
                recebido.extend_from_slice(&espaco[..n]);
                let fim = recebido.windows(4).position(|j| j == b"\r\n\r\n");
                if n == 0 || fim.is_some_and(|f| recebido.len() >= f + 4 + tamanho) {
                    break;
                }
            }
            c.write_all(resposta.as_bytes()).await.expect("responde");
            recebido
        });
        (url, tarefa)
    }

    #[tokio::test]
    async fn envia_bytes_e_le_a_resposta() {
        let (url, recebido) = servidor("HTTP/1.1 201 Created\r\nx-a: b\r\ncontent-length: 6\r\n\r\npronto", 3).await;
        let r = envia("PUT", &format!("{url}/x?y=1"), &[("x-meu", "sim")], Corpo::Bytes("abc".into()), PRAZO)
            .await
            .expect("resposta");
        assert_eq!((r.status, r.cabecalho("x-a")), (201, Some("b")));
        assert_eq!(r.bytes(100).await.expect("corpo"), b"pronto");
        let recebido = String::from_utf8(recebido.await.expect("servidor")).expect("texto");
        assert!(recebido.starts_with("PUT /x?y=1 HTTP/1.1\r\n"), "{recebido}");
        assert!(recebido.contains("x-meu: sim\r\n") && recebido.contains("content-length: 3\r\n"), "{recebido}");
        assert!(recebido.ends_with("\r\n\r\nabc"), "{recebido}");
    }

    #[tokio::test]
    async fn envia_arquivo_com_o_tamanho() {
        let caminho = std::env::temp_dir().join(format!("titan-rede-{}", std::process::id()));
        let conteudo = vec![b'z'; 200_000];
        std::fs::write(&caminho, &conteudo).expect("grava");
        let (url, recebido) = servidor("HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n", conteudo.len()).await;
        let arquivo = tokio::fs::File::open(&caminho).await.expect("abre");
        let corpo = Corpo::Arquivo { arquivo, tamanho: conteudo.len() as u64 };
        let r = envia("PUT", &url, &[], corpo, PRAZO).await.expect("resposta");
        assert_eq!(r.status, 200);
        let recebido = recebido.await.expect("servidor");
        assert!(String::from_utf8_lossy(&recebido[..200]).contains("content-length: 200000\r\n"));
        assert!(recebido.ends_with(&conteudo));
        let _ = std::fs::remove_file(caminho);
    }

    #[tokio::test]
    async fn nao_segue_redirecionamento_e_respeita_o_teto_e_o_prazo() {
        let (url, _s) = servidor("HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:1/\r\ncontent-length: 0\r\n\r\n", 0).await;
        let r = envia("GET", &url, &[], Corpo::Vazio, PRAZO).await.expect("resposta");
        assert_eq!((r.status, r.cabecalho("location")), (302, Some("http://127.0.0.1:1/")));

        let (url, _s) = servidor("HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\n0123456789", 0).await;
        let r = envia("GET", &url, &[], Corpo::Vazio, PRAZO).await.expect("resposta");
        assert!(r.bytes(9).await.is_err());

        // Aceita a conexão e não responde.
        let porta = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("porta");
        let url = format!("http://{}", porta.local_addr().expect("endereço"));
        let erro = envia("GET", &url, &[], Corpo::Vazio, Duration::from_millis(200)).await.err().expect("prazo");
        assert!(erro.contains("sem resposta em 0 s"), "{erro}");
        let erro = envia("GET", "http://127.0.0.1:1/x", &[("authorization", "segredo")], Corpo::Vazio, PRAZO)
            .await
            .err()
            .expect("recusa");
        assert!(erro.starts_with("GET http://127.0.0.1:1/x: ") && !erro.contains("segredo"), "{erro}");
    }

    #[test]
    fn o_tls_tem_raizes() {
        // As do Mozilla estão sempre lá, com ou sem as do sistema.
        let _ = tls();
        assert!(webpki_roots::TLS_SERVER_ROOTS.len() > 50);
    }
}
