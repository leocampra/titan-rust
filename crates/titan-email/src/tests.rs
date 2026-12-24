use std::sync::Arc;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufStream};
use tokio_rustls::rustls;

use super::*;

/// A CA só destes testes e o certificado dela para `localhost` (válidos por
/// 100 anos; a chave da CA não foi guardada).
const CA: &[u8] = include_bytes!("../tests/tls/ca.der");
const CERTIFICADO: &[u8] = include_bytes!("../tests/tls/servidor.der");
const CHAVE: &[u8] = include_bytes!("../tests/tls/servidor.chave.der");

fn tls_do_servidor() -> tokio_rustls::TlsAcceptor {
    #[allow(deprecated)] // O ring, como no `titan-rede`.
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("versões")
        .with_no_client_auth()
        .with_single_cert(
            vec![CERTIFICADO.to_vec().into()],
            rustls::pki_types::PrivatePkcs8KeyDer::from(CHAVE.to_vec()).into(),
        )
        .expect("certificado");
    tokio_rustls::TlsAcceptor::from(Arc::new(config))
}

#[derive(Clone, Copy, PartialEq)]
enum Modo {
    /// Sem TLS, e sem o oferecer.
    Puro,
    /// Oferece STARTTLS.
    StartTls,
    /// TLS desde a conexão.
    Tls,
    /// Recusa o destinatário.
    Recusa,
}

trait Fluxo: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Fluxo for T {}

/// Um servidor SMTP que atende uma conexão e devolve o que ouviu: os
/// comandos (com `[tls]` quando a conversa passa a ser cifrada) e a
/// mensagem.
async fn servidor(modo: Modo) -> (u16, tokio::task::JoinHandle<(Vec<String>, String)>) {
    let porta = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("porta");
    let numero = porta.local_addr().expect("endereço").port();
    let tarefa = tokio::spawn(async move {
        let (mut comandos, mut mensagem) = (Vec::new(), String::new());
        let (conexao, _) = porta.accept().await.expect("conexão");
        let mut fluxo: BufStream<Box<dyn Fluxo>> = if modo == Modo::Tls {
            comandos.push("[tls]".to_string());
            match tls_do_servidor().accept(conexao).await {
                Ok(c) => BufStream::new(Box::new(c)),
                Err(_) => return (comandos, mensagem),
            }
        } else {
            BufStream::new(Box::new(conexao))
        };
        let mut cifrado = modo == Modo::Tls;
        fluxo.write_all(b"220 teste ESMTP\r\n").await.expect("saudação");
        fluxo.flush().await.expect("saudação");
        loop {
            let mut linha = String::new();
            if fluxo.read_line(&mut linha).await.unwrap_or(0) == 0 {
                return (comandos, mensagem);
            }
            let linha = linha.trim_end().to_string();
            comandos.push(linha.clone());
            let palavra = linha.split(' ').next().unwrap_or("").to_ascii_uppercase();
            let resposta = match palavra.as_str() {
                "EHLO" if modo == Modo::StartTls && !cifrado => "250-teste\r\n250-8BITMIME\r\n250 STARTTLS\r\n",
                "EHLO" => "250-teste\r\n250-8BITMIME\r\n250 AUTH PLAIN LOGIN\r\n",
                "STARTTLS" => "220 pode\r\n",
                "AUTH" => "235 entrou\r\n",
                "RCPT" if modo == Modo::Recusa => "550 5.1.1 essa caixa nao existe\r\n",
                "DATA" => "354 manda\r\n",
                "QUIT" => "221 tchau\r\n",
                _ => "250 ok\r\n",
            };
            fluxo.write_all(resposta.as_bytes()).await.expect("responde");
            fluxo.flush().await.expect("responde");
            match palavra.as_str() {
                "STARTTLS" => {
                    comandos.push("[tls]".to_string());
                    cifrado = true;
                    match tls_do_servidor().accept(fluxo.into_inner()).await {
                        Ok(c) => fluxo = BufStream::new(Box::new(c)),
                        Err(_) => return (comandos, mensagem),
                    }
                }
                "DATA" => {
                    loop {
                        let mut linha = String::new();
                        fluxo.read_line(&mut linha).await.expect("mensagem");
                        if linha == ".\r\n" {
                            break;
                        }
                        mensagem.push_str(&linha);
                    }
                    fluxo.write_all(b"250 guardada\r\n").await.expect("responde");
                    fluxo.flush().await.expect("responde");
                }
                "QUIT" => return (comandos, mensagem),
                _ => {}
            }
        }
    });
    (numero, tarefa)
}

fn correio(url: &str) -> Correio {
    Correio::novo(Some(url), Some("Loja do João <nao-responda@loja.com.br>"), &[CA.to_vec()]).unwrap_or_else(|e| panic!("{e}"))
}

fn mensagem() -> Mensagem {
    Mensagem {
        para: "ana@exemplo.com".to_string(),
        assunto: "Confirmação".to_string(),
        texto: "Olá, Ana!\n.\nAté logo.".to_string(),
        html: None,
        responder_para: None,
    }
}

#[tokio::test]
async fn texto_sem_tls() {
    let (porta, s) = servidor(Modo::Puro).await;
    correio(&format!("smtp://127.0.0.1:{porta}?tls=nao")).envia(&mensagem()).await.expect("envia");
    // A conexão fecha com o transporte.
    let (comandos, recebida) = s.await.expect("servidor");
    assert!(comandos.iter().any(|c| c.starts_with("MAIL FROM:<nao-responda@loja.com.br>")), "{comandos:?}");
    assert!(comandos.contains(&"RCPT TO:<ana@exemplo.com>".to_string()), "{comandos:?}");
    assert!(!comandos.iter().any(|c| c.starts_with("AUTH") || c == "[tls]"), "{comandos:?}");
    for trecho in ["To: ana@exemplo.com\r\n", "Content-Type: text/plain; charset=utf-8\r\n", "Date: ", "@loja.com.br>\r\n"] {
        assert!(recebida.contains(trecho), "faltou {trecho:?}\n{recebida}");
    }
    // O cabeçalho em UTF-8 vai codificado (RFC 2047).
    let assunto = recebida.lines().find(|l| l.starts_with("Subject: ")).expect("assunto");
    assert!(assunto.contains("=?utf-8?") && assunto.is_ascii(), "{assunto}");
}

#[tokio::test]
async fn html_e_responder_para() {
    let (porta, s) = servidor(Modo::Puro).await;
    let m = Mensagem {
        html: Some("<p>Olá</p>".to_string()),
        responder_para: Some("Suporte <suporte@loja.com.br>".to_string()),
        ..mensagem()
    };
    correio(&format!("smtp://127.0.0.1:{porta}?tls=nao")).envia(&m).await.expect("envia");
    let (_, recebida) = s.await.expect("servidor");
    for trecho in ["Content-Type: multipart/alternative;", "Content-Type: text/plain", "Content-Type: text/html", "Reply-To: "] {
        assert!(recebida.contains(trecho), "faltou {trecho:?}\n{recebida}");
    }
    let (texto, html) = (recebida.find("text/plain").expect("texto"), recebida.find("text/html").expect("html"));
    assert!(texto < html, "o HTML é a última alternativa, a preferida");
}

#[tokio::test]
async fn a_senha_so_vai_com_tls() {
    for (modo, prefixo) in [(Modo::StartTls, "smtp"), (Modo::Tls, "smtps")] {
        let (porta, s) = servidor(modo).await;
        correio(&format!("{prefixo}://ana%40loja:se%3Anha@1@localhost:{porta}")).envia(&mensagem()).await.expect("envia");
        let (comandos, recebida) = s.await.expect("servidor");
        let (tls, auth) = (
            comandos.iter().position(|c| c == "[tls]").expect("tls"),
            comandos.iter().position(|c| c.starts_with("AUTH PLAIN ")).expect("auth"),
        );
        assert!(tls < auth, "{comandos:?}");
        // "\0ana@loja\0se:nha@1"
        assert_eq!(comandos[auth], "AUTH PLAIN AGFuYUBsb2phAHNlOm5oYUAx");
        assert!(recebida.contains("To: ana@exemplo.com"));
    }
}

#[tokio::test]
async fn sem_starttls_ou_com_certificado_de_outro_nao_envia() {
    // O servidor não oferece STARTTLS (ou alguém no meio o tirou).
    let (porta, s) = servidor(Modo::Puro).await;
    let e = correio(&format!("smtp://ana:segredo@localhost:{porta}")).envia(&mensagem()).await.expect_err("sem TLS");
    assert!(!e.contains("segredo"), "{e}");
    let (comandos, recebida) = s.await.expect("servidor");
    assert!(!comandos.iter().any(|c| c.starts_with("AUTH") || c.starts_with("MAIL")) && recebida.is_empty(), "{comandos:?}");

    // O certificado é de uma CA que não se conhece, ou de outro nome.
    for (host, raizes) in [("localhost", vec![]), ("127.0.0.1", vec![CA.to_vec()])] {
        let (porta, s) = servidor(Modo::Tls).await;
        let c = Correio::novo(Some(&format!("smtps://ana:segredo@{host}:{porta}")), Some("a@b.com"), &raizes).expect("lê");
        let e = c.envia(&mensagem()).await.expect_err("certificado");
        assert!(!e.contains("segredo"), "{e}");
        assert_eq!(s.await.expect("servidor").0, ["[tls]"], "{host}");
    }
}

#[tokio::test]
async fn a_recusa_do_servidor_vira_erro() {
    let (porta, _s) = servidor(Modo::Recusa).await;
    let e = correio(&format!("smtp://127.0.0.1:{porta}?tls=nao")).envia(&mensagem()).await.expect_err("recusa");
    assert!(e.starts_with(&format!("o servidor 127.0.0.1:{porta} não aceitou a mensagem: ")) && e.contains("550"), "{e}");
    let e = correio("smtp://127.0.0.1:1?tls=nao").envia(&mensagem()).await.expect_err("fora do ar");
    assert!(e.starts_with("o servidor 127.0.0.1:1 não aceitou a mensagem: "), "{e}");
}

/// Um dado do usuário não vira outro cabeçalho nem outro destinatário.
#[test]
fn sem_injecao() {
    let c = correio("log:");
    let base = mensagem();
    for (m, campo) in [
        (Mensagem { para: "a@b.com\r\nBcc: c@d.com".into(), ..base.clone() }, "para"),
        (Mensagem { para: "a@b.com, c@d.com".into(), ..base.clone() }, "para"),
        (Mensagem { para: "a@b.com>, <c@d.com".into(), ..base.clone() }, "para"),
        (Mensagem { para: "".into(), ..base.clone() }, "para"),
        (Mensagem { para: "ana".into(), ..base.clone() }, "para"),
        (Mensagem { assunto: "Oi\nBcc: c@d.com".into(), ..base.clone() }, "assunto"),
        (Mensagem { responder_para: Some("x@y.com\r\nX: 1".into()), ..base.clone() }, "responder_para"),
        (Mensagem { responder_para: Some("x@y.com, z@w.com".into()), ..base.clone() }, "responder_para"),
    ] {
        let e = c.monta(&m).expect_err(campo);
        assert!(e.starts_with(&format!("o campo '{campo}' ")), "{m:?}: {e}");
    }
    // Um endereço com nome é um destinatário só.
    let com_nome = Mensagem { para: "Ana Souza <ana@exemplo.com>".into(), ..base };
    let texto = String::from_utf8(c.monta(&com_nome).expect("monta").formatted()).expect("texto");
    assert!(texto.contains("To: \"Ana Souza\" <ana@exemplo.com>\r\n"), "{texto}");
}

#[test]
fn o_log() {
    let mut m = mensagem();
    m.responder_para = Some("x@y.com".to_string());
    let linha: serde_json::Value = serde_json::from_str(&linha_do_log(&m)).expect("JSON");
    assert_eq!(linha["nivel"], "email");
    assert_eq!(linha["texto"], "Olá, Ana!\n.\nAté logo.");
    assert_eq!((&linha["responder_para"], linha.get("html")), (&"x@y.com".into(), None));
}

#[test]
fn a_configuracao() {
    let smtp = |u: &str| match Destino::de_texto(u) {
        Ok(Destino::Smtp { servidor, porta, seguranca, acesso }) => (servidor, porta, seguranca, acesso.is_some()),
        Ok(Destino::Log) => panic!("log"),
        Err(e) => panic!("{u}: {e}"),
    };
    assert_eq!(smtp("smtps://a:b@smtp.x.com"), ("smtp.x.com".to_string(), 465, Seguranca::Tls, true));
    assert_eq!(smtp("smtp://a:b@smtp.x.com/"), ("smtp.x.com".to_string(), 587, Seguranca::StartTls, true));
    assert_eq!(smtp("smtp://mailpit:1025?tls=nao"), ("mailpit".to_string(), 1025, Seguranca::Nenhuma, false));
    assert!(matches!(Destino::de_texto("log:"), Ok(Destino::Log)));
    for url in [
        "smtp.x.com", "http://a:segredo@x.com", "smtps://a:segredo@x.com?tls=nao", "smtp://a:segredo@x.com?tls=nao",
        "smtp://segredo@x.com", "smtp://:segredo@x.com", "smtp://a:segredo@", "smtp://a:segredo@x.com:porta",
        "smtp://a:segredo@x.com?tls=sim", "smtp://a:segredo@x y.com", "smtp://a:%ffsegredo@x.com",
    ] {
        let Err(e) = Destino::de_texto(url) else { panic!("{url} passou") };
        assert!(e.starts_with("TITAN_SMTP_URL: ") && !e.contains("segredo"), "{url}: {e}");
    }
    let erro = |url: Option<&str>, de: Option<&str>| Correio::novo(url, de, &[]).err().expect("erro");
    assert!(erro(None, None).starts_with("este programa envia e-mail: diga por onde em TITAN_SMTP_URL"));
    assert!(erro(Some("smtps://a:b@x.com"), None).starts_with("falta o remetente"));
    assert!(erro(Some("smtps://a:b@x.com"), Some("loja")).starts_with("TITAN_EMAIL_DE: \"loja\" não é um remetente"));
    assert!(Correio::novo(Some("log:"), None, &[]).is_ok());
}
