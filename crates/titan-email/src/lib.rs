//! A capability `email` (Titan Web, T177).
//!
//! ```lua
//! email.envia({
//!     para = u.email,
//!     assunto = "Confirme o seu cadastro",
//!     texto = "Abra este endereço: " .. link
//! })
//! ```
//!
//! O servidor diz por onde:
//!
//! - `TITAN_SMTP_URL`: `smtps://usuario:senha@servidor` (TLS desde o
//!   começo, porta 465) ou `smtp://usuario:senha@servidor` (STARTTLS
//!   **obrigatório**, porta 587). `smtp://127.0.0.1:1025?tls=nao` fala sem
//!   TLS com um servidor de teste, e recusa usuário e senha. `log:` escreve
//!   o e-mail no log, para o desenvolvimento;
//! - `TITAN_EMAIL_DE`: o remetente, `Loja <nao-responda@loja.com.br>`.
//!
//! O que se garante: um destinatário só por mensagem, conferido (um dado do
//! usuário não acrescenta outro); nada de quebra de linha num cabeçalho; a
//! senha só com TLS; e o erro do servidor vira o erro da função, sem ela.

use std::str::FromStr;
use std::sync::OnceLock;
use std::time::Duration;

use lettre::message::{Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Certificate, Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use titan_runtime::Erro;

/// O prazo de cada passo da conversa com o servidor.
const PRAZO: Duration = Duration::from_secs(30);

/// O record `email.Mensagem`: `html` e `responder_para` podem faltar.
#[derive(Clone, Debug, PartialEq)]
pub struct Mensagem {
    pub para: String,
    pub assunto: String,
    pub texto: String,
    pub html: Option<String>,
    pub responder_para: Option<String>,
}

// ---- A configuração ----------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Seguranca {
    /// `smtps://`: TLS desde a conexão.
    Tls,
    /// `smtp://`: STARTTLS, e sem ele não envia.
    StartTls,
    /// `?tls=nao`.
    Nenhuma,
}

#[derive(Clone, PartialEq)]
enum Destino {
    Log,
    Smtp { servidor: String, porta: u16, seguranca: Seguranca, acesso: Option<(String, String)> },
}

struct Correio {
    destino: Destino,
    de: Mailbox,
    transporte: Option<AsyncSmtpTransport<Tokio1Executor>>,
}

static CORREIO: OnceLock<Correio> = OnceLock::new();

impl Destino {
    fn de_texto(texto: &str) -> Result<Destino, String> {
        let erro = |m: &str| Err(format!("TITAN_SMTP_URL: {m}"));
        if texto == "log:" {
            return Ok(Destino::Log);
        }
        let (seguranca, resto) = if let Some(r) = texto.strip_prefix("smtps://") {
            (Seguranca::Tls, r)
        } else if let Some(r) = texto.strip_prefix("smtp://") {
            (Seguranca::StartTls, r)
        } else {
            // O texto pode ter a senha: não aparece na mensagem.
            return erro("use `smtps://usuario:senha@servidor`, `smtp://usuario:senha@servidor` (STARTTLS) ou `log:`.");
        };
        let (resto, opcao) = resto.split_once('?').unwrap_or((resto, ""));
        let seguranca = match (opcao, seguranca) {
            ("", s) => s,
            ("tls=nao", Seguranca::StartTls) => Seguranca::Nenhuma,
            _ => return erro("depois de `?`, só `tls=nao`, e só com `smtp://`."),
        };
        let resto = resto.trim_end_matches('/');
        // A senha pode ter `@`: o servidor é o que vem depois do último.
        let (acesso, endereco) = match resto.rsplit_once('@') {
            Some((a, e)) => (Some(a), e),
            None => (None, resto),
        };
        let acesso = match acesso.map(|a| a.split_once(':')) {
            None => None,
            Some(Some((usuario, senha))) if !usuario.is_empty() => Some((decodifica(usuario)?, decodifica(senha)?)),
            Some(_) => return erro("antes do `@`, vai `usuario:senha`."),
        };
        if acesso.is_some() && seguranca == Seguranca::Nenhuma {
            return erro("com `tls=nao`, o usuário e a senha iriam em texto puro: tire-os, ou use TLS.");
        }
        let padrao = if seguranca == Seguranca::Tls { 465 } else { 587 };
        let (servidor, porta) = match endereco.rsplit_once(':') {
            None => (endereco, padrao),
            Some((s, p)) => match p.parse() {
                Ok(p) => (s, p),
                Err(_) => return erro("a porta não é um número."),
            },
        };
        if servidor.is_empty() || !servidor.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')) {
            return erro("falta o servidor, ou ele tem um caractere que não cabe num nome.");
        }
        Ok(Destino::Smtp { servidor: servidor.to_string(), porta, seguranca, acesso })
    }
}

fn decodifica(texto: &str) -> Result<String, String> {
    percent_encoding::percent_decode_str(texto)
        .decode_utf8()
        .map(|t| t.into_owned())
        .map_err(|_| "TITAN_SMTP_URL: o usuário ou a senha tem um `%` que não é de um texto UTF-8.".to_string())
}

impl Correio {
    fn novo(url: Option<&str>, de: Option<&str>, raizes: &[Vec<u8>]) -> Result<Correio, String> {
        let Some(url) = url.map(str::trim).filter(|u| !u.is_empty()) else {
            return Err("este programa envia e-mail: diga por onde em TITAN_SMTP_URL, como \
                        `smtps://usuario:senha@servidor`, ou `log:` para só escrever no log."
                .to_string());
        };
        let destino = Destino::de_texto(url)?;
        let de = match de.map(str::trim).filter(|d| !d.is_empty()) {
            Some(d) => Mailbox::from_str(d)
                .map_err(|_| format!("TITAN_EMAIL_DE: {d:?} não é um remetente, como `Loja <nao-responda@loja.com.br>`."))?,
            None if destino == Destino::Log => Mailbox::from_str("titan@localhost").expect("remetente fixo"),
            None => {
                return Err("falta o remetente dos e-mails em TITAN_EMAIL_DE, como `Loja <nao-responda@loja.com.br>`."
                    .to_string());
            }
        };
        let transporte = match &destino {
            Destino::Log => None,
            Destino::Smtp { servidor, porta, seguranca, acesso } => {
                let mut t = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(servidor.as_str())
                    .port(*porta)
                    .timeout(Some(PRAZO));
                if *seguranca != Seguranca::Nenhuma {
                    let mut tls = TlsParameters::builder(servidor.clone());
                    for raiz in raizes {
                        if let Ok(c) = Certificate::from_der(raiz.clone()) {
                            tls = tls.add_root_certificate(c);
                        }
                    }
                    let tls = tls.build_rustls().map_err(|e| format!("TITAN_SMTP_URL: o TLS não sobe: {e}"))?;
                    t = t.tls(if *seguranca == Seguranca::Tls { Tls::Wrapper(tls) } else { Tls::Required(tls) });
                }
                if let Some((usuario, senha)) = acesso {
                    t = t.credentials(Credentials::new(usuario.clone(), senha.clone()));
                }
                Some(t.build())
            }
        };
        Ok(Correio { destino, de, transporte })
    }

    fn do_ambiente() -> Result<Correio, String> {
        let v = |n: &str| std::env::var(n).ok();
        Correio::novo(v("TITAN_SMTP_URL").as_deref(), v("TITAN_EMAIL_DE").as_deref(), &titan_rede::raizes_do_sistema())
    }

    fn monta(&self, m: &Mensagem) -> Result<Message, String> {
        // O `lettre` codifica o cabeçalho; uma quebra de linha num deles é
        // erro do programa (ou alguém tentando pôr outro cabeçalho).
        for (campo, valor) in [("para", Some(&m.para)), ("assunto", Some(&m.assunto)), ("responder_para", m.responder_para.as_ref())] {
            if valor.is_some_and(|v| v.chars().any(char::is_control)) {
                return Err(format!("o campo '{campo}' tem uma quebra de linha ou outro caractere de controle."));
            }
        }
        let endereco = |campo: &str, valor: &str| {
            Mailbox::from_str(valor.trim()).map_err(|_| format!("o campo '{campo}' não é um endereço de e-mail: {valor:?}."))
        };
        let mut id = [0u8; 16];
        getrandom::fill(&mut id).map_err(|e| e.to_string())?;
        let id: String = id.iter().map(|b| format!("{b:02x}")).collect();
        let mut mensagem = Message::builder()
            .from(self.de.clone())
            .to(endereco("para", &m.para)?)
            .subject(m.assunto.clone())
            .message_id(Some(format!("<{id}@{}>", self.de.email.domain())));
        if let Some(r) = &m.responder_para {
            mensagem = mensagem.reply_to(endereco("responder_para", r)?);
        }
        let pronta = match &m.html {
            Some(html) => mensagem.multipart(MultiPart::alternative_plain_html(m.texto.clone(), html.clone())),
            None => mensagem.singlepart(SinglePart::plain(m.texto.clone())),
        };
        pronta.map_err(|e| format!("não deu para montar a mensagem: {e}"))
    }

    async fn envia(&self, m: &Mensagem) -> Result<(), String> {
        // Também no `log:`: o erro aparece no desenvolvimento.
        let mensagem = self.monta(m)?;
        let Some(transporte) = &self.transporte else {
            eprintln!("{}", linha_do_log(m));
            return Ok(());
        };
        transporte.send(mensagem).await.map(|_| ()).map_err(|e| {
            let onde = match &self.destino {
                Destino::Smtp { servidor, porta, .. } => format!("{servidor}:{porta}"),
                Destino::Log => String::new(),
            };
            format!("o servidor {onde} não aceitou a mensagem: {}", com_as_causas(&e))
        })
    }
}

fn com_as_causas(e: &dyn std::error::Error) -> String {
    let mut texto = e.to_string();
    let mut causa = e.source();
    while let Some(c) = causa {
        let c_texto = c.to_string();
        if !texto.contains(&c_texto) {
            texto.push_str(&format!(": {c_texto}"));
        }
        causa = c.source();
    }
    texto
}

fn linha_do_log(m: &Mensagem) -> String {
    let mut linha = serde_json::json!({
        "nivel": "email",
        "para": m.para,
        "assunto": m.assunto,
        "texto": m.texto,
    });
    for (campo, valor) in [("html", &m.html), ("responder_para", &m.responder_para)] {
        if let Some(v) = valor {
            linha[campo] = serde_json::Value::from(v.as_str());
        }
    }
    linha.to_string()
}

// ---- A capability --------------------------------------------------------------

/// O servidor gerado chama isto ao subir: a configuração errada aparece ali,
/// e não no primeiro e-mail. Não conecta: o servidor de e-mail fora do ar
/// não impede o programa de subir.
pub fn prepara() -> Result<(), String> {
    if CORREIO.get().is_none() {
        let _ = CORREIO.set(Correio::do_ambiente()?);
    }
    Ok(())
}

/// `email.envia({...})`: entrega ao servidor SMTP, ou falha com o motivo.
pub async fn envia(m: &mut Mensagem) -> Result<(), Erro> {
    let falha = |e: String| Erro::novo(format!("email.envia: {e}"));
    prepara().map_err(falha)?;
    CORREIO.get().expect("preparado acima").envia(m).await.map_err(falha)
}

#[cfg(test)]
mod tests;
