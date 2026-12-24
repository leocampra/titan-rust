//! O envio de arquivos (T175): `multipart/form-data` e o `web.Arquivo`.
//!
//! Um record com um campo `web.Arquivo` (ou `web.Arquivo?`, ou
//! `{web.Arquivo}`) faz a rota aceitar `multipart/form-data`. O handler
//! gerado extrai um [`PedidoComArquivos`] em vez do [`Pedido`]:
//!
//! - os campos de texto viram o formulário, como num corpo
//!   `application/x-www-form-urlencoded`;
//! - cada arquivo vai, em pedaços, para um arquivo temporário (`0600`, nome
//!   aleatório, numa pasta `0700`), apagado quando o último [`Arquivo`] que
//!   o aponta sai de cena;
//! - o tipo é o dos **bytes** ([`tipo_pelos_bytes`]): o `Content-Type` e o
//!   nome que o cliente mandou não decidem nada;
//! - o envio inteiro tem o limite de [`limite_de_envio`] (o `[web]
//!   limite_de_envio` do manifesto, 20 MiB por padrão); as outras rotas
//!   seguem com os 2 MiB de [`LIMITE_DO_CORPO`].
//!
//! As regras `tamanho_maximo` e `tipos` do campo são conferidas por
//! [`tamanho_maximo`] e [`tipos`], na validação do record.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::extract::{FromRequest, Request};

use crate::{LIMITE_DO_CORPO, Pedido, Resposta, erro_json};

/// O limite de envio padrão (20 MiB), quando o programa não diz outro.
pub const LIMITE_DE_ENVIO_PADRAO: usize = 20 * 1024 * 1024;

/// 0: o programa não tem rota com arquivo.
static LIMITE_DE_ENVIO: AtomicUsize = AtomicUsize::new(0);

/// O servidor gerado diz o `[web] limite_de_envio` antes de montar o app
/// (só quando alguma rota recebe arquivo).
pub fn define_limite_de_envio(bytes: usize) {
    LIMITE_DE_ENVIO.store(bytes.max(1), Ordering::Relaxed);
}

/// Os testes voltam ao programa sem rota com arquivo.
#[cfg(test)]
pub(crate) fn esquece_limite_de_envio() {
    LIMITE_DE_ENVIO.store(0, Ordering::Relaxed);
}

/// O limite das rotas com arquivo.
pub fn limite_de_envio() -> usize {
    match LIMITE_DE_ENVIO.load(Ordering::Relaxed) {
        0 => LIMITE_DE_ENVIO_PADRAO,
        n => n,
    }
}

/// O limite da camada que vale para todas as rotas: o maior dos dois, só
/// quando há rota com arquivo. As outras rotas leem no máximo
/// [`LIMITE_DO_CORPO`] por conta própria.
pub(crate) fn limite_da_camada() -> usize {
    match LIMITE_DE_ENVIO.load(Ordering::Relaxed) {
        0 => LIMITE_DO_CORPO,
        n => n.max(LIMITE_DO_CORPO),
    }
}

/// O texto de um tamanho em bytes, como a regra o escreveria.
pub fn tamanho_legivel(bytes: usize) -> String {
    const KB: usize = 1024;
    const MB: usize = 1024 * KB;
    const GB: usize = 1024 * MB;
    match bytes {
        b if b >= GB && b % GB == 0 => format!("{} GB", b / GB),
        b if b >= MB && b % MB == 0 => format!("{} MB", b / MB),
        b if b >= KB && b % KB == 0 => format!("{} KB", b / KB),
        b => format!("{b} bytes"),
    }
}

// ---- O tipo pelos bytes ------------------------------------------------------

/// Os tipos que [`tipo_pelos_bytes`] reconhece, com o nome curto das
/// mensagens. O `titanc` tem a mesma lista (`regras::TIPOS_DE_ARQUIVO`) para
/// recusar, na compilação, um tipo que nunca casaria.
pub const TIPOS: &[(&str, &str)] = &[
    ("image/png", "PNG"),
    ("image/jpeg", "JPEG"),
    ("image/gif", "GIF"),
    ("image/webp", "WebP"),
    ("image/avif", "AVIF"),
    ("image/heic", "HEIC"),
    ("application/pdf", "PDF"),
    ("application/zip", "ZIP"),
    ("application/gzip", "GZIP"),
    ("video/mp4", "MP4"),
    ("audio/mpeg", "MP3"),
    ("text/plain", "texto"),
    ("application/octet-stream", "binário"),
];

/// Quantos bytes do começo bastam para [`tipo_pelos_bytes`].
pub const BYTES_PARA_O_TIPO: usize = 8 * 1024;

/// O tipo de um arquivo pelos primeiros bytes (as "assinaturas"). Texto é o
/// que é UTF-8 sem `\0` nos primeiros [`BYTES_PARA_O_TIPO`] bytes, e HTML e
/// SVG também são texto: nenhum deles sai como `text/html` ou
/// `image/svg+xml`, os tipos que o navegador executaria. O resto é
/// `application/octet-stream`.
pub fn tipo_pelos_bytes(inicio: &[u8]) -> &'static str {
    let b = inicio;
    let comeca = |assinatura: &[u8]| b.starts_with(assinatura);
    if comeca(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if comeca(b"\xFF\xD8\xFF") {
        "image/jpeg"
    } else if comeca(b"GIF87a") || comeca(b"GIF89a") {
        "image/gif"
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        "image/webp"
    } else if comeca(b"%PDF-") {
        "application/pdf"
    } else if comeca(b"PK\x03\x04") || comeca(b"PK\x05\x06") {
        "application/zip"
    } else if comeca(b"\x1F\x8B") {
        "application/gzip"
    } else if b.len() >= 12 && &b[4..8] == b"ftyp" {
        match &b[8..12] {
            b"avif" | b"avis" => "image/avif",
            b"heic" | b"heix" | b"mif1" | b"msf1" => "image/heic",
            _ => "video/mp4",
        }
    } else if comeca(b"ID3") || (b.len() >= 2 && b[0] == 0xFF && b[1] & 0xE0 == 0xE0) {
        "audio/mpeg"
    } else if e_texto(b) {
        "text/plain"
    } else {
        "application/octet-stream"
    }
}

fn e_texto(b: &[u8]) -> bool {
    if b.contains(&0) {
        return false;
    }
    match std::str::from_utf8(b) {
        Ok(_) => true,
        // O corte no fim do pedaço pode partir um caractere: até 3 bytes
        // incompletos no fim ainda são texto.
        Err(e) => e.error_len().is_none() && b.len() - e.valid_up_to() < 4,
    }
}

/// O nome curto de um tipo, para as mensagens.
pub fn nome_do_tipo(tipo: &str) -> &str {
    TIPOS.iter().find(|(t, _)| *t == tipo).map_or(tipo, |(_, n)| n)
}

// ---- O arquivo ---------------------------------------------------------------

/// `web.Arquivo`: um arquivo enviado, num arquivo temporário. Clonar não
/// copia: os clones apontam o mesmo arquivo, que some com o último.
#[derive(Clone)]
pub struct Arquivo(Arc<Interno>);

struct Interno {
    nome: String,
    tipo: &'static str,
    tamanho: u64,
    caminho: PathBuf,
}

impl Drop for Interno {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.caminho);
    }
}

impl Arquivo {
    /// O nome que o cliente mandou, limpo: só a última parte do caminho, sem
    /// controle, com até 255 bytes. É para mostrar; nunca para gravar.
    pub fn nome(&self) -> &str {
        &self.0.nome
    }

    /// O tipo pelos bytes ([`tipo_pelos_bytes`]).
    pub fn tipo(&self) -> &'static str {
        self.0.tipo
    }

    pub fn tamanho(&self) -> u64 {
        self.0.tamanho
    }

    /// O arquivo temporário, para quem o guarda (a capability `arquivos`).
    pub fn caminho(&self) -> &Path {
        &self.0.caminho
    }

    /// Um arquivo a partir de bytes em memória (os testes; e quem gera um
    /// arquivo no servidor). Vai para um temporário como o enviado.
    pub fn de_bytes(nome: &str, bytes: &[u8]) -> std::io::Result<Arquivo> {
        let (caminho, mut f) = temporario()?;
        std::io::Write::write_all(&mut f, bytes)?;
        let inicio = &bytes[..bytes.len().min(BYTES_PARA_O_TIPO)];
        Ok(Arquivo(Arc::new(Interno {
            nome: nome_limpo(nome),
            tipo: tipo_pelos_bytes(inicio),
            tamanho: bytes.len() as u64,
            caminho,
        })))
    }
}

impl std::fmt::Debug for Arquivo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Arquivo")
            .field("nome", &self.0.nome)
            .field("tipo", &self.0.tipo)
            .field("tamanho", &self.0.tamanho)
            .finish()
    }
}

/// Dois `Arquivo` são iguais quando são o mesmo envio.
impl PartialEq for Arquivo {
    fn eq(&self, outro: &Self) -> bool {
        Arc::ptr_eq(&self.0, &outro.0)
    }
}

/// No JSON, o que se pode mostrar: o nome, o tipo e o tamanho.
impl titan_json::serde::Serialize for Arquivo {
    fn serialize<S: titan_json::serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use titan_json::serde::ser::SerializeStruct;
        let mut m = s.serialize_struct("Arquivo", 3)?;
        m.serialize_field("nome", &self.0.nome)?;
        m.serialize_field("tamanho", &self.0.tamanho)?;
        m.serialize_field("tipo", self.0.tipo)?;
        m.end()
    }
}

/// Um arquivo não vem de JSON: só de `multipart/form-data`.
impl<'de> titan_json::serde::Deserialize<'de> for Arquivo {
    fn deserialize<D: titan_json::serde::Deserializer<'de>>(_: D) -> Result<Self, D::Error> {
        Err(titan_json::serde::de::Error::custom(
            "um arquivo só chega num envio multipart/form-data, e não em JSON",
        ))
    }
}

/// `a:nome()`, `a:tipo()` e `a:tamanho()` no Titan.
pub fn arquivo_nome(a: &mut Arquivo) -> String {
    a.nome().to_string()
}

pub fn arquivo_tipo(a: &mut Arquivo) -> String {
    a.tipo().to_string()
}

pub fn arquivo_tamanho(a: &mut Arquivo) -> i64 {
    a.tamanho() as i64
}

/// `a:texto()`: o conteúdo, se for UTF-8 (um CSV, por exemplo); senão, `nil`.
pub fn arquivo_texto(a: &mut Arquivo) -> Option<String> {
    std::fs::read_to_string(a.caminho()).ok()
}

fn nome_limpo(nome: &str) -> String {
    let ultimo = nome.rsplit(['/', '\\']).next().unwrap_or("");
    let mut limpo: String = ultimo.chars().filter(|c| !c.is_control()).collect();
    if limpo.len() > 255 {
        let mut fim = 255;
        while !limpo.is_char_boundary(fim) {
            fim -= 1;
        }
        limpo.truncate(fim);
    }
    limpo
}

/// A pasta dos temporários: `TITAN_TEMP`, ou a do sistema, com
/// `titan-envios` (`0700`).
fn pasta_temporaria() -> std::io::Result<PathBuf> {
    let base = std::env::var_os("TITAN_TEMP").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let pasta = base.join("titan-envios");
    let mut criar = std::fs::DirBuilder::new();
    criar.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut criar, 0o700);
    criar.create(&pasta)?;
    Ok(pasta)
}

fn temporario() -> std::io::Result<(PathBuf, std::fs::File)> {
    let pasta = pasta_temporaria()?;
    let mut aleatorio = [0u8; 16];
    getrandom::fill(&mut aleatorio).map_err(|e| std::io::Error::other(e.to_string()))?;
    let nome: String = aleatorio.iter().map(|b| format!("{b:02x}")).collect();
    let caminho = pasta.join(nome);
    let mut abrir = std::fs::OpenOptions::new();
    abrir.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut abrir, 0o600);
    let f = abrir.open(&caminho)?;
    Ok((caminho, f))
}

// ---- A leitura do envio ------------------------------------------------------

/// O [`Pedido`] de uma rota que recebe arquivo: aceita
/// `multipart/form-data` até [`limite_de_envio`], e os outros corpos como o
/// [`Pedido`] comum.
pub struct PedidoComArquivos(pub Pedido);

/// O `boundary` de um `Content-Type: multipart/form-data`.
pub(crate) fn fronteira(cabecalhos: &axum::http::HeaderMap) -> Option<String> {
    let tipo = cabecalhos.get(axum::http::header::CONTENT_TYPE)?.to_str().ok()?;
    let (essencia, _) = tipo.split_once(';').unwrap_or((tipo, ""));
    if !essencia.trim().eq_ignore_ascii_case("multipart/form-data") {
        return None;
    }
    multer::parse_boundary(tipo).ok()
}

fn grande_demais() -> Resposta {
    erro_json(
        413,
        &format!("o envio passa de {}.", tamanho_legivel(limite_de_envio())),
    )
}

impl<S: Send + Sync> FromRequest<S> for PedidoComArquivos {
    type Rejection = Resposta;

    async fn from_request(req: Request, estado: &S) -> Result<Self, Self::Rejection> {
        let Some(fronteira) = fronteira(req.headers()) else {
            return Pedido::from_request(req, estado).await.map(PedidoComArquivos);
        };
        let limite = limite_de_envio();
        let declarado = req
            .headers()
            .get(axum::http::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse::<usize>().ok());
        if declarado.is_some_and(|n| n > limite) {
            return Err(grande_demais());
        }
        let (partes, corpo) = req.into_parts();
        let mut pedido = Pedido::de_partes_sem_corpo(partes, estado).await;
        let restricoes = multer::Constraints::new().size_limit(
            multer::SizeLimit::new()
                .whole_stream(limite as u64)
                // Um campo de texto é um campo de formulário: o limite de
                // todo o resto.
                .per_field(limite as u64),
        );
        let mut envio = multer::Multipart::with_constraints(corpo.into_data_stream(), fronteira, restricoes);
        let mut textos: Vec<(String, String)> = Vec::new();
        let mut arquivos: Vec<(String, Arquivo)> = Vec::new();
        let mut texto_total = 0usize;
        loop {
            let campo = match envio.next_field().await {
                Ok(Some(c)) => c,
                Ok(None) => break,
                Err(e) => return Err(erro_de_envio(e)),
            };
            let Some(nome) = campo.name().map(str::to_string) else {
                continue;
            };
            match campo.file_name().map(str::to_string) {
                // O `<input type="file">` sem nada escolhido manda a parte
                // com o nome vazio: o campo não veio.
                Some(arquivo) if arquivo.is_empty() => {
                    let _ = campo.bytes().await.map_err(erro_de_envio)?;
                }
                Some(arquivo) => arquivos.push((nome, recebe(campo, &arquivo).await?)),
                None => {
                    let bytes = campo.bytes().await.map_err(erro_de_envio)?;
                    texto_total += bytes.len();
                    if texto_total > LIMITE_DO_CORPO {
                        return Err(erro_json(
                            413,
                            &format!("os campos de texto do envio passam de {LIMITE_DO_CORPO} bytes."),
                        ));
                    }
                    let Ok(texto) = String::from_utf8(bytes.to_vec()) else {
                        return Err(erro_json(400, &format!("o campo '{nome}' do envio não é UTF-8.")));
                    };
                    textos.push((nome, texto));
                }
            }
        }
        pedido.recebe_envio(textos, arquivos);
        Ok(PedidoComArquivos(pedido))
    }
}

/// Quanto do começo de um envio o [`metodo_do_envio`] olha.
const COMECO_DO_ENVIO: usize = 4 * 1024;

/// O `_metodo` de um envio `multipart/form-data` (T175), que o `<form acao>`
/// põe como o primeiro campo: lê só o começo do corpo e o devolve inteiro,
/// com o que já leu na frente. `None` se o primeiro campo é outro.
pub(crate) async fn metodo_do_envio(corpo: axum::body::Body, fronteira: &str) -> (Option<String>, axum::body::Body) {
    use http_body_util::BodyExt;
    let mut corpo = corpo;
    let mut comeco: Vec<u8> = Vec::new();
    let mut lidos: Vec<Result<axum::body::Bytes, axum::Error>> = Vec::new();
    let mut metodo = None;
    while comeco.len() < COMECO_DO_ENVIO {
        let Some(quadro) = corpo.frame().await else { break };
        let dados = match quadro.map(|q| q.into_data()) {
            Ok(Ok(d)) => d,
            Ok(Err(_)) => continue,
            Err(e) => {
                lidos.push(Err(e));
                break;
            }
        };
        comeco.extend_from_slice(&dados);
        lidos.push(Ok(dados));
        match primeiro_campo(&comeco, fronteira) {
            PrimeiroCampo::Falta => {}
            PrimeiroCampo::Outro => break,
            PrimeiroCampo::Metodo(m) => {
                metodo = Some(m);
                break;
            }
        }
    }
    let resto = Box::pin(corpo.into_data_stream());
    let inteiro = Remontado { lidos: lidos.into_iter(), resto };
    (metodo, axum::body::Body::from_stream(inteiro))
}

enum PrimeiroCampo {
    /// Ainda não chegou inteiro.
    Falta,
    Outro,
    Metodo(String),
}

/// O primeiro campo do envio é o `_metodo`? O `multer` lê o corpo inteiro;
/// aqui só o começo interessa, e o formato dele é o que o navegador escreve.
fn primeiro_campo(comeco: &[u8], fronteira: &str) -> PrimeiroCampo {
    let abre = format!("--{fronteira}\r\n");
    if comeco.len() < abre.len() {
        return if abre.as_bytes().starts_with(comeco) { PrimeiroCampo::Falta } else { PrimeiroCampo::Outro };
    }
    let Some(parte) = comeco.strip_prefix(abre.as_bytes()) else {
        return PrimeiroCampo::Outro;
    };
    let acha = |onde: &[u8], o_que: &[u8]| onde.windows(o_que.len()).position(|j| j == o_que);
    let Some(fim) = acha(parte, b"\r\n\r\n") else {
        return PrimeiroCampo::Falta;
    };
    let cabecalhos = String::from_utf8_lossy(&parte[..fim]).to_ascii_lowercase();
    if !cabecalhos.contains("name=\"_metodo\"") || cabecalhos.contains("filename") {
        return PrimeiroCampo::Outro;
    }
    let valor = &parte[fim + 4..];
    match acha(valor, format!("\r\n--{fronteira}").as_bytes()) {
        Some(n) => PrimeiroCampo::Metodo(String::from_utf8_lossy(&valor[..n]).into_owned()),
        None => PrimeiroCampo::Falta,
    }
}

/// O corpo de novo: os pedaços já lidos e, depois, o resto.
struct Remontado {
    lidos: std::vec::IntoIter<Result<axum::body::Bytes, axum::Error>>,
    resto: std::pin::Pin<Box<axum::body::BodyDataStream>>,
}

impl futures_core::Stream for Remontado {
    type Item = Result<axum::body::Bytes, axum::Error>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        match self.lidos.next() {
            Some(pedaco) => std::task::Poll::Ready(Some(pedaco)),
            None => self.resto.as_mut().poll_next(cx),
        }
    }
}

fn erro_de_envio(e: multer::Error) -> Resposta {
    match e {
        multer::Error::StreamSizeExceeded { .. } | multer::Error::FieldSizeExceeded { .. } => grande_demais(),
        outro => erro_json(400, &format!("o envio multipart/form-data está malformado: {outro}.")),
    }
}

/// Grava um arquivo do envio no temporário, em pedaços, guardando o começo
/// para o tipo.
async fn recebe(mut campo: multer::Field<'_>, nome: &str) -> Result<Arquivo, Resposta> {
    use tokio::io::AsyncWriteExt;
    let falha = |e: std::io::Error| {
        crate::servidor::registra_aviso(&format!("não deu para gravar um arquivo enviado: {e}"));
        erro_json(500, "não deu para receber o arquivo.")
    };
    let (caminho, f) = temporario().map_err(falha)?;
    // A partir daqui, o `Interno` apaga o temporário em qualquer saída.
    let mut interno = Interno { nome: nome_limpo(nome), tipo: "application/octet-stream", tamanho: 0, caminho };
    let mut f = tokio::fs::File::from_std(f);
    let mut inicio: Vec<u8> = Vec::new();
    loop {
        let pedaco = match campo.chunk().await {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(e) => return Err(erro_de_envio(e)),
        };
        if inicio.len() < BYTES_PARA_O_TIPO {
            let falta = BYTES_PARA_O_TIPO - inicio.len();
            inicio.extend_from_slice(&pedaco[..pedaco.len().min(falta)]);
        }
        interno.tamanho += pedaco.len() as u64;
        f.write_all(&pedaco).await.map_err(falha)?;
    }
    f.flush().await.map_err(falha)?;
    interno.tipo = tipo_pelos_bytes(&inicio);
    Ok(Arquivo(Arc::new(interno)))
}

// ---- O campo do record -------------------------------------------------------

/// Um campo `web.Arquivo`, `web.Arquivo?` ou `{web.Arquivo}` de um record
/// montado do envio.
pub trait DoEnvio: Sized {
    fn de_arquivos(arquivos: Vec<Arquivo>) -> Result<Self, String>;
}

impl DoEnvio for Arquivo {
    fn de_arquivos(mut arquivos: Vec<Arquivo>) -> Result<Self, String> {
        arquivos.pop().ok_or_else(|| "obrigatório".to_string())
    }
}

impl DoEnvio for Option<Arquivo> {
    fn de_arquivos(mut arquivos: Vec<Arquivo>) -> Result<Self, String> {
        Ok(arquivos.pop())
    }
}

impl DoEnvio for Vec<Arquivo> {
    fn de_arquivos(arquivos: Vec<Arquivo>) -> Result<Self, String> {
        Ok(arquivos)
    }
}

// ---- As regras ---------------------------------------------------------------

/// `tamanho_maximo "5 MB"`: cada arquivo do campo até `maximo` bytes.
pub fn tamanho_maximo(
    erros: &mut HashMap<String, String>,
    caminho: &str,
    arquivos: &[Arquivo],
    maximo: u64,
    escrito: &str,
) {
    if arquivos.iter().any(|a| a.tamanho() > maximo) && !erros.contains_key(caminho) {
        erros.insert(caminho.to_string(), format!("deve ter até {escrito}"));
    }
}

/// `tipos "image/png", "image/jpeg"`: cada arquivo do campo de um dos tipos,
/// pelos bytes.
pub fn tipos(erros: &mut HashMap<String, String>, caminho: &str, arquivos: &[Arquivo], aceitos: &[&str]) {
    if arquivos.iter().all(|a| aceitos.contains(&a.tipo())) || erros.contains_key(caminho) {
        return;
    }
    let nomes: Vec<&str> = aceitos.iter().map(|t| nome_do_tipo(t)).collect();
    let lista = match nomes.as_slice() {
        [um] => um.to_string(),
        [resto @ .., ultimo] => format!("{} ou {ultimo}", resto.join(", ")),
        [] => String::new(),
    };
    erros.insert(caminho.to_string(), format!("deve ser {lista}"));
}

/// `415` para uma rota com arquivo que recebeu JSON (`Content-Type`
/// errado): o record tem arquivo, e arquivo só vem em multipart.
pub fn so_multipart(record: &str) -> Resposta {
    erro_json(
        415,
        &format!(
            "esta rota recebe '{record}', que tem arquivo: envie o corpo em multipart/form-data \
             (o `<form>` do Titan já faz isso)."
        ),
    )
}
