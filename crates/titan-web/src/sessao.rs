//! A sessão (T160): um cookie cifrado e autenticado, e a capability
//! `sessao` que o programa usa.
//!
//! **Por que num cookie, e não num banco.** Funciona sem banco e com mais de
//! um processo, como o padrão do Rails. O conteúdo é cifrado com
//! XChaCha20-Poly1305: quem tem o cookie não lê nem muda nada, e um cookie
//! adulterado vale como "sem sessão". A chave vem de `TITAN_SEGREDO` (pelo
//! menos 32 caracteres, passados pelo SHA-256 com o nome do uso); sem ela,
//! é aleatória por processo, e a sessão não sobrevive a um reinício.
//!
//! **Fixação de sessão** (o que a troca de id no login protege) não cabe
//! aqui: toda mudança cifra de novo com outro nonce, e quem plantou um
//! cookie antigo não tem o novo. O que um cookie não faz é ser revogado
//! antes de expirar; a expiração por inatividade fica dentro do conteúdo
//! cifrado (`TITAN_SESSAO_MINUTOS`, padrão 120).
//!
//! **O ciclo.** O middleware [`camada`] guarda o cookie recebido num
//! `task_local`, sem abrir. A primeira leitura ou escrita do programa o
//! abre. No fim, se a sessão mudou, a resposta leva o cookie novo; se o
//! controlador falhou ([`desfazer`], chamado pelas respostas de erro), o que
//! ele mudou não vale, como o banco e o estado.
//!
//! **Flash.** O que `avisa` guarda vale na próxima requisição que abrir a
//! sessão, e só nela, lido ou não (como no Laravel).
//!
//! **O login** (T171). `entra(id, versao, lembrar)` grava o usuário, a
//! versão da sessão dele e a hora de entrada, e troca o segredo do CSRF.
//! A vida da sessão:
//! - sem uso, ela vence em `TITAN_SESSAO_MINUTOS` (120); com `lembrar`, em
//!   `TITAN_SESSAO_LEMBRAR_DIAS` (30), e o cookie ganha `Max-Age`, para
//!   sobreviver ao fechamento do navegador;
//! - o login tem um teto que o uso não renova, `TITAN_SESSAO_MAXIMO_DIAS`
//!   (30) desde a entrada (ASVS V3.3.2): passado, o usuário sai, e o resto
//!   da sessão fica;
//! - a revogação antes disso é do programa: ele guarda a versão no usuário
//!   e a incrementa ao trocar a senha ou em "sair de todos os aparelhos", e
//!   o `usuario -> f` (T172) recusa a sessão de versão velha.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::LazyLock;

use axum::extract::Request;
use axum::http::HeaderValue;
use axum::middleware::Next;
use axum::response::Response;
use base64::Engine as _;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use sha2::Digest as _;

/// O nome do cookie no loopback (o desenvolvimento, em HTTP).
pub const COOKIE: &str = "titan_sessao";

/// O nome do cookie fora do loopback (T167, ASVS V3.4.4): com o prefixo
/// `__Host-`, o navegador só o aceita com `Secure`, `Path=/` e sem
/// `Domain`, vindo do próprio host. Um subdomínio vizinho não planta uma
/// sessão sua no lugar desta.
pub const COOKIE_SEGURO: &str = "__Host-titan_sessao";

/// O nome do cookie para o host da requisição.
pub fn nome_do_cookie(loopback: bool) -> &'static str {
    if loopback { COOKIE } else { COOKIE_SEGURO }
}

/// O maior cookie que os navegadores guardam com certeza (4096 bytes com o
/// nome e os atributos): acima disso, a resposta é 500, com o motivo no log.
pub const LIMITE_DO_COOKIE: usize = 3800;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// O que vai cifrado no cookie.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Dados {
    /// O que o programa guardou (`sessao.define`).
    pub valores: BTreeMap<String, String>,
    /// O flash: o que vale na próxima requisição.
    pub flash: BTreeMap<String, String>,
    /// O segredo do token CSRF (T161), em base64; vazio até ser preciso.
    pub csrf: String,
    /// Quando expira, em milissegundos desde a época.
    pub expira: u64,
    /// O login (T171): o usuário, a versão da sessão dele, se pediu para
    /// ser lembrado e quando entrou (milissegundos desde a época).
    pub login: Option<Login>,
}

/// O usuário que entrou (T171).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Login {
    pub usuario: i64,
    pub versao: i64,
    pub lembrar: bool,
    pub entrou: u64,
}

impl Dados {
    fn vazia(&self) -> bool {
        self.valores.is_empty() && self.flash.is_empty() && self.csrf.is_empty() && self.login.is_none()
    }

    /// Tudo menos a expiração: o que, mudado, regrava o cookie.
    fn conteudo(&self) -> Dados {
        Dados { expira: 0, ..self.clone() }
    }

    fn para_json(&self) -> String {
        let mut json = serde_json::json!({
            "v": self.valores,
            "f": self.flash,
            "c": self.csrf,
            "e": self.expira,
        });
        if let Some(l) = &self.login {
            json["u"] = serde_json::json!([l.usuario, l.versao, l.lembrar, l.entrou]);
        }
        json.to_string()
    }

    fn de_json(texto: &str) -> Option<Dados> {
        let v: serde_json::Value = serde_json::from_str(texto).ok()?;
        let mapa = |chave: &str| -> Option<BTreeMap<String, String>> {
            v.get(chave)?
                .as_object()?
                .iter()
                .map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        };
        // O login é opcional (o cookie de antes da T171 não o tem), mas, se
        // veio, tem de estar inteiro.
        let login = match v.get("u") {
            None => None,
            Some(u) => {
                let u = u.as_array()?;
                let [usuario, versao, lembrar, entrou] = u.as_slice() else {
                    return None;
                };
                Some(Login {
                    usuario: usuario.as_i64()?,
                    versao: versao.as_i64()?,
                    lembrar: lembrar.as_bool()?,
                    entrou: entrou.as_u64()?,
                })
            }
        };
        Some(Dados {
            valores: mapa("v")?,
            flash: mapa("f")?,
            csrf: v.get("c")?.as_str()?.to_string(),
            expira: v.get("e")?.as_u64()?,
            login,
        })
    }
}

/// A sessão de uma requisição.
#[derive(Default)]
pub(crate) struct Contexto {
    /// O valor do cookie recebido, ainda fechado.
    bruto: Option<String>,
    /// O host é de loopback: o cookie vai sem `Secure` (o desenvolvimento
    /// roda em HTTP).
    loopback: bool,
    /// O caminho da requisição, com a query: o `_volta` de um formulário
    /// desenhado nela (T163).
    caminho: String,
    /// O `If-None-Match` da requisição (T176, [`ja_tem`]).
    se_mudou: Option<String>,
    /// Aberta: o que estava no cookie (`None` se não havia, ou se não
    /// valia) e o estado atual.
    aberta: Option<(Option<Dados>, Dados)>,
    /// O flash da requisição anterior, que esta lê.
    flash_anterior: BTreeMap<String, String>,
    /// O controlador falhou: o que ele mudou não vale.
    desfeita: bool,
    /// T162: o envio de formulário que, se falhar com erros de campo, volta
    /// à página dele.
    reexibicao: Option<Reexibicao>,
    /// T162: o flash que o próprio framework gravou (os erros e o que foi
    /// enviado). Vale mesmo quando a requisição é desfeita.
    flash_do_framework: BTreeMap<String, String>,
}

/// T162: para onde volta um envio de formulário que falha, e o que ele
/// mandou.
#[derive(Debug)]
pub(crate) struct Reexibicao {
    pub volta: String,
    pub acao: String,
    pub enviados: Vec<(String, String)>,
}

/// As chaves do flash da reexibição. Começam com `_`, que `avisa` não usa.
const FLASH_ERROS: &str = "_erros";
const FLASH_ENVIADOS: &str = "_enviados";
const FLASH_ACAO: &str = "_acao";

tokio::task_local! {
    static CONTEXTO: RefCell<Contexto>;
}

fn agora_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Um número positivo do ambiente, ou o padrão.
fn do_ambiente(nome: &str, padrao: u64) -> u64 {
    std::env::var(nome)
        .ok()
        .and_then(|m| m.trim().parse::<u64>().ok())
        .filter(|m| *m > 0)
        .unwrap_or(padrao)
}

const DIA_MS: u64 = 24 * 60 * 60 * 1000;

/// A duração da sessão sem uso, em milissegundos: `TITAN_SESSAO_MINUTOS`,
/// ou, para quem entrou com `lembrar`, `TITAN_SESSAO_LEMBRAR_DIAS` (T171).
fn duracao_ms(lembrar: bool) -> u64 {
    if lembrar {
        do_ambiente("TITAN_SESSAO_LEMBRAR_DIAS", 30).saturating_mul(DIA_MS)
    } else {
        do_ambiente("TITAN_SESSAO_MINUTOS", 120).saturating_mul(60 * 1000)
    }
}

/// O teto do login, desde a entrada, que o uso não renova (T171).
fn maximo_do_login_ms() -> u64 {
    do_ambiente("TITAN_SESSAO_MAXIMO_DIAS", 30).saturating_mul(DIA_MS)
}

/// `TITAN_SEGREDO` curto demais (ou vazio): a mensagem para quem sobe o
/// servidor. `None` quando está bom ou ausente.
pub fn confere_segredo() -> Option<String> {
    let segredo = std::env::var("TITAN_SEGREDO").ok()?;
    (segredo.chars().count() < 32).then(|| {
        "TITAN_SEGREDO precisa ter pelo menos 32 caracteres (é dele que sai a chave que cifra a \
         sessão): gere um com `openssl rand -base64 48`."
            .to_string()
    })
}

static CHAVE: LazyLock<[u8; 32]> = LazyLock::new(|| match std::env::var("TITAN_SEGREDO") {
    Ok(segredo) if !segredo.is_empty() => {
        let mut h = sha2::Sha256::new();
        h.update(b"titan-sessao-v1\0");
        h.update(segredo.as_bytes());
        h.finalize().into()
    }
    _ => {
        crate::servidor::registra_aviso(
            "sem TITAN_SEGREDO: a sessão usa uma chave aleatória deste processo e não sobrevive a \
             um reinício (nem vale em outro processo).",
        );
        aleatorio::<32>()
    }
});

/// Bytes aleatórios do sistema.
pub(crate) fn aleatorio<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    if getrandom::fill(&mut b).is_err() {
        titan_runtime::abortar("não foi possível ler bytes aleatórios do sistema.");
    }
    b
}

/// Cifra os dados no valor do cookie: o nonce e o texto cifrado, em
/// base64 sem preenchimento. O nome do cookie entra como dado associado.
fn fecha(dados: &Dados) -> String {
    let cifra = XChaCha20Poly1305::new((&*CHAVE).into());
    let nonce = aleatorio::<24>();
    let json = dados.para_json();
    let cifrado = cifra
        .encrypt(XNonce::from_slice(&nonce), Payload { msg: json.as_bytes(), aad: COOKIE.as_bytes() })
        .unwrap_or_else(|_| titan_runtime::abortar("não foi possível cifrar a sessão."));
    let mut tudo = nonce.to_vec();
    tudo.extend(cifrado);
    B64.encode(tudo)
}

/// O cookie de um usuário que acabou de entrar, num pedido de `localhost`
/// (T189, o `entra` do navegador dos testes): o nome e o valor.
pub(crate) fn cookie_de_login(usuario: i64, versao: i64) -> (String, String) {
    let agora = agora_ms();
    let dados = Dados {
        expira: agora + duracao_ms(false),
        login: Some(Login { usuario, versao, lembrar: false, entrou: agora }),
        ..Dados::default()
    };
    (nome_do_cookie(true).to_string(), fecha(&dados))
}

/// Abre o valor do cookie: `None` se foi adulterado, se é de outra chave ou
/// se expirou.
fn abre(valor: &str, agora: u64) -> Option<Dados> {
    let tudo = B64.decode(valor).ok()?;
    if tudo.len() < 24 + 16 {
        return None;
    }
    let (nonce, cifrado) = tudo.split_at(24);
    let cifra = XChaCha20Poly1305::new((&*CHAVE).into());
    let json = cifra
        .decrypt(XNonce::from_slice(nonce), Payload { msg: cifrado, aad: COOKIE.as_bytes() })
        .ok()?;
    let dados = Dados::de_json(std::str::from_utf8(&json).ok()?)?;
    (dados.expira > agora).then_some(dados)
}

/// O valor do cookie da sessão num cabeçalho `Cookie`: só o do nome deste
/// host (fora do loopback, o `__Host-`).
fn do_cabecalho(req: &Request, nome: &str) -> Option<String> {
    req.headers()
        .get_all(axum::http::header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|par| par.trim().split_once('='))
        .find(|(n, _)| *n == nome)
        .map(|(_, valor)| valor.to_string())
}

/// O host da requisição é de loopback (`localhost`, `127.0.0.1`, `::1`).
pub(crate) fn e_loopback(req: &Request) -> bool {
    let host = req
        .headers()
        .get(axum::http::header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let sem_porta = if let Some(resto) = host.strip_prefix('[') {
        resto.split(']').next().unwrap_or("")
    } else {
        host.rsplit_once(':').map_or(host, |(h, _)| h)
    };
    matches!(sem_porta, "localhost" | "127.0.0.1" | "::1") || sem_porta.ends_with(".localhost")
}

/// O middleware: a sessão da requisição num `task_local`, e o cookie novo na
/// resposta quando ela mudou.
pub async fn camada(req: Request, next: Next) -> Response {
    let loopback = e_loopback(&req);
    let contexto = Contexto {
        bruto: do_cabecalho(&req, nome_do_cookie(loopback)),
        loopback,
        caminho: req.uri().path_and_query().map_or_else(|| "/".to_string(), |p| p.as_str().to_string()),
        se_mudou: req
            .headers()
            .get(axum::http::header::IF_NONE_MATCH)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string),
        ..Contexto::default()
    };
    let aceita = req
        .headers()
        .get(axum::http::header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let id = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let ((mut resposta, contexto), pendentes) = CONTEXTO
        .scope(
            RefCell::new(contexto),
            crate::ao_fim::escopo(async move {
                // T184: o idioma da requisição, e o `Vary` de quem dependeu
                // do cabeçalho (e, sem escolha na sessão, do cookie).
                let (mut resposta, pelo_cabecalho) = crate::idioma::escopo(aceita.as_deref(), next.run(req)).await;
                if pelo_cabecalho {
                    resposta
                        .headers_mut()
                        .append(axum::http::header::VARY, HeaderValue::from_static("accept-language, cookie"));
                }
                let contexto = CONTEXTO.with(|c| std::mem::take(&mut *c.borrow_mut()));
                (resposta, contexto)
            }),
        )
        .await;
    // T176: os arquivos guardados ou apagados acompanham o desfecho.
    pendentes.conclui(!contexto.desfeita).await;
    // T167 (ASVS V8.2.1): a resposta que usou a sessão é deste usuário, e
    // nenhum cache a guarda, salvo se a rota disser outra coisa.
    if contexto.aberta.is_some() && !resposta.headers().contains_key(axum::http::header::CACHE_CONTROL) {
        resposta
            .headers_mut()
            .insert(axum::http::header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    }
    match cookie_da_resposta(contexto, agora_ms()) {
        Ok(None) => {}
        Ok(Some(cookie)) => {
            if let Ok(v) = HeaderValue::from_str(&cookie) {
                resposta.headers_mut().append(axum::http::header::SET_COOKIE, v);
            }
        }
        Err(mensagem) => {
            use axum::response::IntoResponse;
            return crate::falhou(&id, &mensagem).into_response();
        }
    }
    resposta
}

/// O `Set-Cookie` do fim da requisição: `None` quando nada muda.
fn cookie_da_resposta(contexto: Contexto, agora: u64) -> Result<Option<String>, String> {
    let Some((antes, depois)) = contexto.aberta else {
        return Ok(None);
    };
    let mut depois = if contexto.desfeita {
        // T162: o que o controlador mudou não vale, mas o flash da
        // reexibição, sim (o `unico` do banco falha dentro do controlador).
        if contexto.flash_do_framework.is_empty() {
            return Ok(None);
        }
        let mut base = antes.clone().unwrap_or_default();
        base.flash.clear();
        base
    } else {
        depois
    };
    depois.flash.extend(contexto.flash_do_framework.clone());
    let atributos = if contexto.loopback {
        "Path=/; HttpOnly; SameSite=Lax"
    } else {
        "Path=/; HttpOnly; SameSite=Lax; Secure"
    };
    let nome = nome_do_cookie(contexto.loopback);
    if depois.vazia() {
        // Não havia sessão, ou ela acabou: o cookie que veio (mesmo
        // inválido ou expirado) sai.
        return Ok(contexto
            .bruto
            .is_some()
            .then(|| format!("{nome}=; {atributos}; Max-Age=0")));
    }
    let lembrar = depois.login.is_some_and(|l| l.lembrar);
    let duracao = duracao_ms(lembrar);
    let mudou = antes.as_ref().map(Dados::conteudo) != Some(depois.conteudo());
    // Sem mudança, o cookie só é regravado quando passou da metade da vida.
    let renova = antes.as_ref().is_none_or(|a| a.expira < agora + duracao / 2);
    if !mudou && !renova {
        return Ok(None);
    }
    depois.expira = agora + duracao;
    let mut valor = fecha(&depois);
    // T162: um envio grande demais para voltar inteiro volta só com os
    // erros (o formulário aparece vazio, mas aparece).
    if valor.len() > LIMITE_DO_COOKIE && depois.flash.remove(FLASH_ENVIADOS).is_some() {
        valor = fecha(&depois);
    }
    if valor.len() > LIMITE_DO_COOKIE {
        return Err(format!(
            "a sessão passou de {LIMITE_DO_COOKIE} bytes ({}) e não cabe num cookie: guarde nela \
             ids, e não os dados.",
            valor.len()
        ));
    }
    // Com `lembrar`, o cookie sobrevive ao fechamento do navegador.
    let max_age = if lembrar { format!("; Max-Age={}", duracao / 1000) } else { String::new() };
    Ok(Some(format!("{nome}={valor}; {atributos}{max_age}")))
}

/// A sessão aberta da requisição, para ler ou mudar. Fora de uma requisição
/// (`./app semear`, um programa com `main`), é erro do programa.
pub(crate) fn com<R>(f: impl FnOnce(&mut Dados, &BTreeMap<String, String>) -> R) -> R {
    let r = CONTEXTO.try_with(|c| {
        let mut c = c.borrow_mut();
        if c.aberta.is_none() {
            let agora = agora_ms();
            let antes = c.bruto.as_deref().and_then(|v| abre(v, agora));
            let mut atual = antes.clone().unwrap_or_default();
            c.flash_anterior = std::mem::take(&mut atual.flash);
            // T171: passado o teto desde a entrada, o usuário sai (o resto
            // da sessão fica, e o cookie é regravado sem o login).
            if atual.login.is_some_and(|l| agora >= l.entrou.saturating_add(maximo_do_login_ms())) {
                atual.login = None;
            }
            c.aberta = Some((antes, atual));
        }
        let Contexto { aberta, flash_anterior, .. } = &mut *c;
        let (_, atual) = aberta.as_mut().expect("aberta acima");
        f(atual, flash_anterior)
    });
    r.unwrap_or_else(|_| titan_runtime::abortar("a sessão só existe dentro de uma requisição ao servidor."))
}

/// Há uma requisição em curso (a sessão existe).
pub(crate) fn na_requisicao() -> bool {
    CONTEXTO.try_with(|_| ()).is_ok()
}

/// O caminho da requisição em curso, com a query (T163); `/` fora de uma.
pub(crate) fn caminho_atual() -> String {
    CONTEXTO.try_with(|c| c.borrow().caminho.clone()).unwrap_or_else(|_| "/".to_string())
}

/// O navegador já tem esta versão (T176): o `ETag` está no `If-None-Match`
/// da requisição. A compressão pode ter deixado o dele fraco (`W/`).
pub fn ja_tem(etag: &str) -> bool {
    let conhecidos = CONTEXTO.try_with(|c| c.borrow().se_mudou.clone()).ok().flatten();
    conhecidos.is_some_and(|c| c.split(',').any(|e| e.trim().trim_start_matches("W/") == etag))
}

/// O controlador falhou: o que ele mudou na sessão não vale. Fora de uma
/// requisição, não faz nada.
pub(crate) fn desfazer() {
    let _ = CONTEXTO.try_with(|c| c.borrow_mut().desfeita = true);
}

// ---- a capability `sessao` ------------------------------------------------

/// `sessao.le(chave)`: o valor guardado, ou `nil`.
pub fn le(chave: &str) -> Option<String> {
    com(|d, _| d.valores.get(chave).cloned())
}

/// `sessao.define(chave, valor)`.
pub fn define(chave: &str, valor: &str) {
    com(|d, _| {
        d.valores.insert(chave.to_string(), valor.to_string());
    })
}

/// `sessao.remove(chave)`.
pub fn remove(chave: &str) {
    com(|d, _| {
        d.valores.remove(chave);
    })
}

/// `sessao.limpa()`: tudo, inclusive o flash e o segredo do CSRF (o
/// logout).
pub fn limpa() {
    com(|d, _| *d = Dados::default())
}

/// `sessao.renova()`: um segredo de CSRF novo e o cookie cifrado de novo
/// (o login, T161 e F6). Um token mostrado antes não vale mais.
pub fn renova() {
    com(|d, _| d.csrf = B64.encode(aleatorio::<32>()))
}

/// `sessao.token_csrf()` (T161): o token que vai no formulário (`_csrf`) ou
/// no cabeçalho `X-Titan-CSRF`. O segredo fica na sessão (criado aqui, na
/// primeira vez); o token é ele mascarado com um pad novo a cada chamada,
/// para a página comprimida não repetir os mesmos bytes (BREACH).
pub fn token_csrf() -> String {
    let segredo = com(|d, _| {
        if d.csrf.is_empty() {
            d.csrf = B64.encode(aleatorio::<32>());
        }
        B64.decode(&d.csrf).unwrap_or_default()
    });
    let pad = aleatorio::<32>();
    let mut token = pad.to_vec();
    token.extend(pad.iter().zip(&segredo).map(|(p, s)| p ^ s));
    B64.encode(token)
}

/// O token veio do segredo desta sessão (T161), comparado em tempo
/// constante. Sem segredo na sessão, nenhum token vale.
pub(crate) fn confere_token(token: &str) -> bool {
    let Ok(bytes) = B64.decode(token.trim()) else {
        return false;
    };
    if bytes.len() != 64 {
        return false;
    }
    let segredo = com(|d, _| B64.decode(&d.csrf).unwrap_or_default());
    if segredo.len() != 32 {
        return false;
    }
    let (pad, mascarado) = bytes.split_at(32);
    let diferenca = pad
        .iter()
        .zip(mascarado)
        .zip(&segredo)
        .fold(0u8, |acc, ((p, m), s)| acc | ((p ^ m) ^ s));
    diferenca == 0
}

/// A requisição trouxe o cookie da sessão (T161: a API que o recebe é
/// autenticada por cookie, e precisa do token).
pub(crate) fn veio_com_cookie() -> bool {
    CONTEXTO.try_with(|c| c.borrow().bruto.is_some()).unwrap_or(false)
}

/// T162: o envio de formulário desta requisição volta para `volta` se
/// falhar com erros de campo.
pub(crate) fn prepara_reexibicao(reexibicao: Reexibicao) {
    let _ = CONTEXTO.try_with(|c| c.borrow_mut().reexibicao = Some(reexibicao));
}

/// T162: o envio falhou com estes erros. Se a requisição é um envio de
/// formulário (preparado), guarda os erros e o que veio no flash do
/// framework e devolve para onde voltar; senão, `None` (o 422 em JSON).
pub(crate) fn reexibe(erros: &std::collections::HashMap<String, String>) -> Option<String> {
    let reexibicao = CONTEXTO.try_with(|c| c.borrow_mut().reexibicao.take()).ok()??;
    // Abre a sessão (para o cookie sair no fim).
    com(|_, _| ());
    let erros: BTreeMap<&String, &String> = erros.iter().collect();
    let mut enviados: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (k, v) in &reexibicao.enviados {
        enviados.entry(k).or_default().push(v);
    }
    let flash = [
        (FLASH_ERROS, serde_json::json!(erros).to_string()),
        (FLASH_ENVIADOS, serde_json::json!(enviados).to_string()),
        (FLASH_ACAO, reexibicao.acao.clone()),
    ];
    let _ = CONTEXTO.try_with(|c| {
        c.borrow_mut().flash_do_framework.extend(flash.map(|(k, v)| (k.to_string(), v)));
    });
    Some(reexibicao.volta)
}

/// O objeto JSON de uma chave do flash anterior.
fn do_flash_anterior(chave: &str) -> Option<serde_json::Map<String, serde_json::Value>> {
    let texto = com(|_, anterior| anterior.get(chave).cloned())?;
    match serde_json::from_str(&texto) {
        Ok(serde_json::Value::Object(m)) => Some(m),
        _ => None,
    }
}

/// `sessao.erro(campo)` (T162): a mensagem do campo no envio anterior que
/// falhou, ou `nil`.
pub fn erro(campo: &str) -> Option<String> {
    do_flash_anterior(FLASH_ERROS)?.get(campo)?.as_str().map(str::to_string)
}

/// `sessao.enviado(campo)` (T162): o que veio no campo no envio anterior
/// que falhou (o último, se veio mais de um), ou `nil`.
pub fn enviado(campo: &str) -> Option<String> {
    enviados(campo).pop()
}

/// Todos os valores do campo no envio anterior que falhou (os `<select
/// multiple>` e as caixas de mesmo nome, T163).
pub fn enviados(campo: &str) -> Vec<String> {
    do_flash_anterior(FLASH_ENVIADOS)
        .and_then(|m| m.get(campo).and_then(|v| v.as_array()).cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect()
}

/// O caminho (a `action`) do envio anterior que falhou, para o template
/// mostrar os erros só no formulário que os causou (T163).
pub fn acao_anterior() -> Option<String> {
    com(|_, anterior| anterior.get(FLASH_ACAO).cloned())
}

/// `sessao.entra(id, versao, lembrar)` (T171): o usuário entrou. Troca o
/// segredo do CSRF (um token mostrado antes do login não vale depois) e
/// cifra a sessão de novo: o cookie de antes, que alguém tenha plantado,
/// não leva o login.
pub fn entra(usuario: i64, versao: i64, lembrar: bool) {
    renova();
    com(|d, _| {
        d.login = Some(Login { usuario, versao, lembrar, entrou: agora_ms() });
    })
}

/// `sessao.sai()` (T171): o logout. A sessão inteira sai (os valores, o
/// flash e o segredo do CSRF), e o cookie é apagado. Um `avisa` depois
/// dele vale na próxima página. O idioma escolhido (T184) fica: sair da
/// conta não muda a língua da página.
pub fn sai() {
    let idioma = le(crate::idioma::NA_SESSAO);
    limpa();
    if let Some(idioma) = idioma {
        define(crate::idioma::NA_SESSAO, &idioma);
    }
}

/// O idioma que a pessoa escolheu (T184), sem abrir a sessão de quem não tem
/// uma: abrir a tiraria do cache.
pub(crate) fn idioma() -> Option<String> {
    let tem = CONTEXTO
        .try_with(|c| {
            let c = c.borrow();
            c.aberta.is_some() || c.bruto.is_some()
        })
        .unwrap_or(false);
    if tem { le(crate::idioma::NA_SESSAO) } else { None }
}

/// `sessao.usuario()` (T171): o id de quem entrou, ou `nil`.
pub fn usuario() -> Option<i64> {
    com(|d, _| d.login.map(|l| l.usuario))
}

/// `sessao.versao()` (T171): a versão da sessão gravada no login (0 sem
/// login), para o programa comparar com a do usuário.
pub fn versao() -> i64 {
    com(|d, _| d.login.map_or(0, |l| l.versao))
}

/// `sessao.avisa(texto)`: a mensagem flash, para a próxima página.
pub fn avisa(texto: &str) {
    com(|d, _| {
        d.flash.insert("aviso".to_string(), texto.to_string());
    })
}

/// `sessao.aviso()`: a mensagem flash da requisição anterior, ou `nil`.
pub fn aviso() -> Option<String> {
    com(|_, anterior| anterior.get("aviso").cloned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contexto(bruto: Option<String>) -> Contexto {
        Contexto { bruto, loopback: false, ..Contexto::default() }
    }

    /// Roda `f` como uma requisição com o cookie `bruto`, e devolve o
    /// `Set-Cookie`.
    async fn requisicao<R>(bruto: Option<&str>, f: impl FnOnce() -> R) -> (R, Option<String>) {
        let (r, c) = CONTEXTO
            .scope(RefCell::new(contexto(bruto.map(str::to_string))), async move {
                let r = f();
                (r, CONTEXTO.with(|c| std::mem::take(&mut *c.borrow_mut())))
            })
            .await;
        (r, cookie_da_resposta(c, agora_ms()).expect("cabe"))
    }

    fn valor(cookie: &str) -> &str {
        cookie.split_once('=').expect("=").1.split(';').next().expect("valor")
    }

    #[tokio::test]
    async fn define_le_flash_e_limpa_entre_requisicoes() {
        // Sem tocar na sessão, nenhum cookie.
        let (_, c) = requisicao(None, || ()).await;
        assert_eq!(c, None);
        let (_, c) = requisicao(None, || {
            define("usuario", "7");
            avisa("Salvo.");
        })
        .await;
        let c = c.expect("cookie novo");
        // Fora do loopback, com o prefixo `__Host-` (T167).
        assert!(c.starts_with("__Host-titan_sessao="), "{c}");
        assert!(c.ends_with("; Path=/; HttpOnly; SameSite=Lax; Secure"), "{c}");
        assert!(!c.contains("usuario") && !c.contains("Salvo"), "o conteúdo vai cifrado: {c}");
        // A próxima lê o valor e o flash, que some dela em diante.
        let ((u, a), c2) = requisicao(Some(valor(&c)), || (le("usuario"), aviso())).await;
        assert_eq!((u.as_deref(), a.as_deref()), (Some("7"), Some("Salvo.")));
        let c2 = c2.expect("o flash saiu: cookie novo");
        let ((u, a), c3) = requisicao(Some(valor(&c2)), || (le("usuario"), aviso())).await;
        assert_eq!((u.as_deref(), a), (Some("7"), None));
        assert_eq!(c3, None, "nada mudou");
        // `limpa` apaga o cookie.
        let (_, c4) = requisicao(Some(valor(&c2)), limpa).await;
        assert_eq!(c4.as_deref(), Some("__Host-titan_sessao=; Path=/; HttpOnly; SameSite=Lax; Secure; Max-Age=0"));
    }

    #[tokio::test]
    async fn entra_sai_e_o_lembrar() {
        // Sem login.
        let ((u, v), _) = requisicao(None, || (usuario(), versao())).await;
        assert_eq!((u, v), (None, 0));
        // Antes do login, um token do formulário de entrar.
        let (token_antes, c) = requisicao(None, || {
            define("carrinho", "3");
            token_csrf()
        })
        .await;
        let c = c.expect("cookie");
        // O login troca o segredo do CSRF e guarda o resto da sessão.
        let (valia, c2) = requisicao(Some(valor(&c)), || {
            let valia = confere_token(&token_antes);
            entra(42, 3, false);
            valia
        })
        .await;
        assert!(valia);
        let c2 = c2.expect("cookie com o login");
        assert!(!c2.contains("Max-Age"), "sem lembrar, cookie de sessão do navegador: {c2}");
        let ((u, v, carrinho, valeu), _) = requisicao(Some(valor(&c2)), || {
            (usuario(), versao(), le("carrinho"), confere_token(&token_antes))
        })
        .await;
        assert_eq!((u, v, carrinho.as_deref(), valeu), (Some(42), 3, Some("3"), false));
        // `sai` apaga tudo; o `avisa` depois dele vale na próxima.
        let (_, c3) = requisicao(Some(valor(&c2)), || {
            sai();
            avisa("Você saiu.");
        })
        .await;
        let c3 = c3.expect("cookie só com o aviso");
        let ((u, carrinho, a), _) = requisicao(Some(valor(&c3)), || (usuario(), le("carrinho"), aviso())).await;
        assert_eq!((u, carrinho, a.as_deref()), (None, None, Some("Você saiu.")));
        // Com lembrar, o cookie tem `Max-Age` de 30 dias.
        let (_, c4) = requisicao(None, || entra(7, 1, true)).await;
        let c4 = c4.expect("cookie");
        assert!(c4.ends_with("; Secure; Max-Age=2592000"), "{c4}");
        let (u, _) = requisicao(Some(valor(&c4)), usuario).await;
        assert_eq!(u, Some(7));
    }

    #[tokio::test]
    async fn o_login_tem_teto_que_o_uso_nao_renova() {
        // Entrou há 31 dias, e a sessão foi usada ontem (não venceu).
        let agora = agora_ms();
        let dados = Dados {
            valores: BTreeMap::from([("tema".to_string(), "escuro".to_string())]),
            csrf: B64.encode(aleatorio::<32>()),
            expira: agora + DIA_MS,
            login: Some(Login { usuario: 9, versao: 1, lembrar: true, entrou: agora - 31 * DIA_MS }),
            ..Dados::default()
        };
        let cookie = fecha(&dados);
        let ((u, tema), c) = requisicao(Some(&cookie), || (usuario(), le("tema"))).await;
        // O usuário saiu, o resto ficou, e o cookie é regravado sem o login.
        assert_eq!((u, tema.as_deref()), (None, Some("escuro")));
        let c = c.expect("regravado");
        assert!(!c.contains("Max-Age"), "{c}");
        let (u, _) = requisicao(Some(valor(&c)), usuario).await;
        assert_eq!(u, None);
        // Dentro do teto, continua.
        let dentro = Dados {
            login: Some(Login { usuario: 9, versao: 1, lembrar: true, entrou: agora - 29 * DIA_MS }),
            ..dados
        };
        let (u, _) = requisicao(Some(&fecha(&dentro)), usuario).await;
        assert_eq!(u, Some(9));
    }

    #[test]
    fn o_login_incompleto_no_cookie_nao_vale() {
        let base = r#"{"v":{},"f":{},"c":"","e":1}"#;
        assert_eq!(Dados::de_json(base).expect("sem login").login, None);
        let com = r#"{"v":{},"f":{},"c":"","e":1,"u":[1,2,true,3]}"#;
        assert_eq!(
            Dados::de_json(com).expect("com login").login,
            Some(Login { usuario: 1, versao: 2, lembrar: true, entrou: 3 })
        );
        for ruim in [r#""u":[1,2,true]"#, r#""u":[1,"2",true,3]"#, r#""u":7"#] {
            let texto = format!(r#"{{"v":{{}},"f":{{}},"c":"","e":1,{ruim}}}"#);
            assert_eq!(Dados::de_json(&texto), None, "{texto}");
        }
    }

    #[tokio::test]
    async fn cookie_adulterado_ou_expirado_vale_como_sem_sessao() {
        let (_, c) = requisicao(None, || define("papel", "admin")).await;
        let original = valor(&c.expect("cookie")).to_string();
        let mut bytes = B64.decode(&original).expect("base64");
        let meio = bytes.len() / 2;
        bytes[meio] ^= 1;
        let adulterado = B64.encode(&bytes);
        let (papel, c) = requisicao(Some(&adulterado), || le("papel")).await;
        assert_eq!(papel, None);
        // O cookie que não vale sai.
        assert!(c.expect("apaga").contains("Max-Age=0"));
        for lixo in ["", "abc", "!!!", &original[..20]] {
            let (papel, _) = requisicao(Some(lixo), || le("papel")).await;
            assert_eq!(papel, None, "{lixo:?}");
        }
        // Expirado: a hora de expirar está dentro do conteúdo cifrado.
        let mut d = Dados::default();
        d.valores.insert("papel".into(), "admin".into());
        d.expira = agora_ms() - 1;
        assert_eq!(abre(&fecha(&d), agora_ms()), None);
        d.expira = agora_ms() + 60_000;
        assert_eq!(abre(&fecha(&d), agora_ms()).map(|x| x.valores), Some(d.valores.clone()));
    }

    #[tokio::test]
    async fn desfeita_nao_grava_e_cookie_grande_e_erro() {
        let (_, c) = CONTEXTO
            .scope(RefCell::new(contexto(None)), async {
                define("x", "1");
                desfazer();
                ((), cookie_da_resposta(CONTEXTO.with(|c| std::mem::take(&mut *c.borrow_mut())), agora_ms()))
            })
            .await;
        assert_eq!(c, Ok(None));
        let (_, c) = CONTEXTO
            .scope(RefCell::new(contexto(None)), async {
                define("grande", &"x".repeat(5000));
                ((), cookie_da_resposta(CONTEXTO.with(|c| std::mem::take(&mut *c.borrow_mut())), agora_ms()))
            })
            .await;
        assert!(c.expect_err("grande demais").contains("não cabe num cookie"));
        // No loopback, sem `Secure`.
        let mut ctx = contexto(None);
        ctx.loopback = true;
        let (_, c) = CONTEXTO
            .scope(RefCell::new(ctx), async {
                define("x", "1");
                ((), cookie_da_resposta(CONTEXTO.with(|c| std::mem::take(&mut *c.borrow_mut())), agora_ms()))
            })
            .await;
        assert!(c.expect("cabe").expect("cookie").ends_with("; Path=/; HttpOnly; SameSite=Lax"));
    }

    #[tokio::test]
    async fn token_csrf_mascarado_e_conferido() {
        let ((t1, t2), c) = requisicao(None, || (token_csrf(), token_csrf())).await;
        assert_ne!(t1, t2, "cada página mostra o segredo com outro pad");
        let cookie = c.expect("o segredo entrou na sessão");
        let (ok, _) = requisicao(Some(valor(&cookie)), || {
            (confere_token(&t1), confere_token(&t2), confere_token("x"), confere_token(&t1[..40]))
        })
        .await;
        assert_eq!(ok, (true, true, false, false));
        // Um token de outra sessão, ou depois de `renova`, não vale.
        let (t3, _) = requisicao(None, token_csrf).await;
        let (ok, c) = requisicao(Some(valor(&cookie)), || {
            let antes = confere_token(&t3);
            renova();
            (antes, confere_token(&t1))
        })
        .await;
        assert_eq!(ok, (false, false));
        assert!(c.is_some());
        // Sem segredo na sessão, nenhum token vale.
        let (ok, _) = requisicao(None, || confere_token(&t1)).await;
        assert!(!ok);
    }

    #[tokio::test]
    async fn reexibicao_sobrevive_ao_desfazer_e_vale_uma_vez() {
        let (_, c) = requisicao(None, || define("usuario", "7")).await;
        let cookie = c.expect("cookie");
        // O controlador mudou a sessão e falhou: a mudança não vale, a
        // reexibição sim.
        let (volta, c) = requisicao(Some(valor(&cookie)), || {
            define("usuario", "intruso");
            prepara_reexibicao(Reexibicao {
                volta: "/novo".into(),
                acao: "/gastos".into(),
                enviados: vec![("nome".into(), "Ana".into()), ("tag".into(), "a".into()), ("tag".into(), "b".into())],
            });
            desfazer();
            reexibe(&[("nome".to_string(), "já existe".to_string())].into())
        })
        .await;
        assert_eq!(volta.as_deref(), Some("/novo"));
        let c = c.expect("o flash da reexibição sai mesmo desfeita");
        let ((u, e, n, tags, acao), c2) = requisicao(Some(valor(&c)), || {
            (le("usuario"), erro("nome"), enviado("nome"), enviados("tag"), acao_anterior())
        })
        .await;
        assert_eq!(u.as_deref(), Some("7"));
        assert_eq!((e.as_deref(), n.as_deref()), (Some("já existe"), Some("Ana")));
        assert_eq!(tags, ["a", "b"]);
        assert_eq!(acao.as_deref(), Some("/gastos"));
        // Na seguinte, não está mais.
        let ((e, n), _) = requisicao(Some(valor(&c2.expect("o flash saiu"))), || (erro("nome"), enviado("nome"))).await;
        assert_eq!((e, n), (None, None));
        // Sem preparar (a API, o envio do runtime), nada de reexibição.
        let (volta, c) = requisicao(None, || reexibe(&[("x".to_string(), "y".to_string())].into())).await;
        assert_eq!((volta, c), (None, None));
        // Um envio grande demais volta só com os erros.
        let (_, c) = requisicao(None, || {
            prepara_reexibicao(Reexibicao {
                volta: "/".into(),
                acao: "/t".into(),
                enviados: vec![("texto".into(), "x".repeat(5000))],
            });
            reexibe(&[("texto".to_string(), "longo demais".to_string())].into())
        })
        .await;
        let ((e, n), _) = requisicao(Some(valor(&c.expect("cabe sem o enviado"))), || (erro("texto"), enviado("texto"))).await;
        assert_eq!((e.as_deref(), n), (Some("longo demais"), None));
    }

    #[test]
    fn loopback_pelo_host() {
        let req = |host: &str| Request::builder().header("host", host).body(axum::body::Body::empty()).expect("req");
        for h in ["localhost:8000", "127.0.0.1:3000", "[::1]:80", "localhost", "app.localhost:9"] {
            assert!(e_loopback(&req(h)), "{h}");
        }
        for h in ["exemplo.com", "192.168.18.10:8000", "localhost.exemplo.com", "[2001:db8::1]:80"] {
            assert!(!e_loopback(&req(h)), "{h}");
        }
    }
}
