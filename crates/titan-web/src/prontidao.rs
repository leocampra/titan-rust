//! A saúde e a prontidão do processo (T193), para quem o opera.
//!
//! - `/_titan/saude` diz que o processo atende. Não olha o banco: o
//!   orquestrador mata quem não responde aqui, e reiniciar todas as réplicas
//!   não conserta um banco fora do ar.
//! - `/_titan/pronto` diz se ele deve receber requisições. É 503 quando o
//!   banco não responde, e desde a ordem de parar: o proxy deixa de mandar
//!   gente nova enquanto o servidor ainda atende (`TITAN_ESPERA_AO_PARAR`).
//!
//! As duas ficam por fora das camadas do `app`: quem as chama é uma máquina,
//! a cada poucos segundos, e cada chamada seria uma linha a mais no log.

use std::future::Future;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::pin::Pin;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use axum::Router;
use axum::http::{HeaderValue, StatusCode, Version, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

pub const SAUDE: &str = "/_titan/saude";
pub const PRONTO: &str = "/_titan/pronto";

/// O que o programa confere antes de se dizer pronto: o banco, se o usa.
pub type Conferencia = fn() -> Pin<Box<dyn Future<Output = Result<(), String>> + Send>>;

static CONFERENCIA: OnceLock<Conferencia> = OnceLock::new();

/// A ordem de parar já veio.
static PARANDO: AtomicBool = AtomicBool::new(false);

/// Quanto o banco tem para responder.
const PRAZO: Duration = Duration::from_secs(2);

/// Por quanto tempo uma resposta do banco vale para os próximos pedidos: a
/// rota é pública, e não pode virar um jeito de ocupar o pool.
const VALIDADE: Duration = Duration::from_secs(1);

/// A última conferência. O lock também faz os pedidos simultâneos dividirem
/// uma só.
static ULTIMA: tokio::sync::Mutex<Option<(Instant, bool)>> = tokio::sync::Mutex::const_new(None);

/// O programa com banco diz como conferi-lo (o código gerado chama).
pub fn define(conferencia: Conferencia) {
    let _ = CONFERENCIA.set(conferencia);
}

/// A partir daqui o `/_titan/pronto` é 503, e cada resposta fecha a conexão:
/// o proxy não reaproveita uma que está para acabar.
pub(crate) fn vai_parar() {
    PARANDO.store(true, Ordering::Relaxed);
}

/// As duas rotas, com o `app` atrás delas.
pub(crate) fn por_fora(app: Router) -> Router {
    Router::new()
        .route(SAUDE, get(async || responde(StatusCode::OK, "ok")))
        .route(PRONTO, get(pronto))
        .fallback_service(app)
        .layer(axum::middleware::map_response(fecha_se_vai_parar))
}

fn responde(status: StatusCode, estado: &'static str) -> Response {
    let cabecalhos = [
        (header::CONTENT_TYPE, "application/json"),
        (header::CACHE_CONTROL, "no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    (status, cabecalhos, format!("{{\"status\":\"{estado}\"}}")).into_response()
}

async fn pronto() -> Response {
    if PARANDO.load(Ordering::Relaxed) {
        return responde(StatusCode::SERVICE_UNAVAILABLE, "parando");
    }
    let Some(conferencia) = CONFERENCIA.get() else {
        return responde(StatusCode::OK, "pronto");
    };
    let mut ultima = ULTIMA.lock().await;
    let bem = match *ultima {
        Some((quando, bem)) if quando.elapsed() < VALIDADE => bem,
        _ => {
            let resultado = match tokio::time::timeout(PRAZO, conferencia()).await {
                Ok(r) => r,
                Err(_) => Err(format!("não respondeu em {} s", PRAZO.as_secs())),
            };
            let antes = ultima.is_none_or(|(_, bem)| bem);
            // Quem opera vê o motivo no log, uma vez por mudança.
            match &resultado {
                Err(motivo) if antes => {
                    crate::servidor::registra_aviso(&format!("o banco não responde, e o servidor não está pronto: {motivo}"));
                }
                Ok(()) if !antes => crate::servidor::registra_aviso("o banco voltou a responder."),
                _ => {}
            }
            *ultima = Some((Instant::now(), resultado.is_ok()));
            resultado.is_ok()
        }
    };
    if bem { responde(StatusCode::OK, "pronto") } else { responde(StatusCode::SERVICE_UNAVAILABLE, "sem banco") }
}

async fn fecha_se_vai_parar(mut resposta: Response) -> Response {
    if PARANDO.load(Ordering::Relaxed) && resposta.version() < Version::HTTP_2 {
        resposta.headers_mut().insert(header::CONNECTION, HeaderValue::from_static("close"));
    }
    resposta
}

/// `TITAN_ESPERA_AO_PARAR`: quantos segundos o servidor segue atendendo, já
/// fora de `/_titan/pronto`, depois da ordem de parar.
pub(crate) fn espera_ao_parar(valor: Option<&str>) -> Result<Duration, String> {
    let Some(valor) = valor.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(Duration::ZERO);
    };
    match valor.parse::<u64>() {
        Ok(n) if n <= 300 => Ok(Duration::from_secs(n)),
        _ => Err(format!("TITAN_ESPERA_AO_PARAR é um número de segundos, de 0 a 300, e é '{valor}'.")),
    }
}

/// Onde o servidor deste mesmo ambiente ouve: o endereço de `TITAN_ENDERECO`,
/// com a própria máquina no lugar de "todas as interfaces".
fn endereco_local(endereco: &str) -> Result<SocketAddr, String> {
    let mut achado = endereco
        .to_socket_addrs()
        .ok()
        .and_then(|mut e| e.next())
        .ok_or_else(|| format!("TITAN_ENDERECO não é um endereço: '{endereco}'."))?;
    if achado.port() == 0 {
        return Err("com a porta 0 em TITAN_ENDERECO, não há como saber em que porta o servidor ouve.".to_string());
    }
    if achado.ip().is_unspecified() {
        achado.set_ip(match achado.ip() {
            IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::LOCALHOST),
        });
    }
    Ok(achado)
}

/// O status que o servidor em `onde` dá para a própria saúde.
fn pergunta(onde: SocketAddr) -> std::io::Result<String> {
    let prazo = Duration::from_secs(3);
    let mut conexao = TcpStream::connect_timeout(&onde, prazo)?;
    conexao.set_read_timeout(Some(prazo))?;
    conexao.set_write_timeout(Some(prazo))?;
    write!(conexao, "GET {SAUDE} HTTP/1.1\r\nHost: {onde}\r\nConnection: close\r\n\r\n")?;
    let mut resposta = Vec::new();
    conexao.take(4096).read_to_end(&mut resposta)?;
    let texto = String::from_utf8_lossy(&resposta);
    Ok(texto.split_whitespace().nth(1).unwrap_or_default().to_string())
}

/// `./app saude`: pergunta ao servidor deste ambiente se ele atende, para o
/// `HEALTHCHECK` de uma imagem sem `curl`. Devolve o código de saída.
pub fn saude() -> i32 {
    let endereco = std::env::var("TITAN_ENDERECO").unwrap_or_else(|_| "127.0.0.1:8000".to_string());
    let resultado = endereco_local(&endereco).and_then(|onde| match pergunta(onde) {
        Ok(status) if status == "200" => Ok(onde),
        Ok(status) => Err(format!("o servidor em http://{onde} respondeu {status} em {SAUDE}.")),
        Err(e) => Err(format!("o servidor em http://{onde} não responde: {e}")),
    });
    match resultado {
        Ok(onde) => {
            println!("o servidor em http://{onde} responde.");
            0
        }
        Err(mensagem) => {
            eprintln!("{mensagem}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t193_o_endereco_do_proprio_servidor() {
        let local = |e: &str| endereco_local(e).map(|a| a.to_string());
        assert_eq!(local("0.0.0.0:8000").as_deref(), Ok("127.0.0.1:8000"));
        assert_eq!(local("[::]:80").as_deref(), Ok("[::1]:80"));
        assert_eq!(local("127.0.0.1:81").as_deref(), Ok("127.0.0.1:81"));
        assert_eq!(local("10.1.2.3:81").as_deref(), Ok("10.1.2.3:81"));
        assert!(local("127.0.0.1:0").expect_err("a porta 0").contains("porta 0"));
        assert!(local("8000").expect_err("sem host").contains("TITAN_ENDERECO"));
    }

    #[test]
    fn t193_a_espera_ao_parar() {
        assert_eq!(espera_ao_parar(None), Ok(Duration::ZERO));
        assert_eq!(espera_ao_parar(Some(" ")), Ok(Duration::ZERO));
        assert_eq!(espera_ao_parar(Some("5")), Ok(Duration::from_secs(5)));
        for errado in ["-1", "5s", "301"] {
            assert!(espera_ao_parar(Some(errado)).expect_err(errado).contains(errado));
        }
    }
}
