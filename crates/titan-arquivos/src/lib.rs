//! A capability `arquivos` (Titan Web, T176): o que fazer com um
//! `web.Arquivo` depois que a requisição acaba.
//!
//! ```lua
//! function cria(r: NovoRecibo): web.Resposta
//!     local chave = arquivos.guarda(r.foto, "recibos")
//!     Recibo.criar({descricao = r.descricao, foto = chave, nome = r.foto:nome()})
//!     ...
//! function foto(id: integer): web.Resposta
//!     ...
//!     return arquivos.serve(recibo.foto, recibo.nome)
//! ```
//!
//! - **A chave** (`recibos/3f9c...e1.png`) é o que o programa guarda no
//!   banco: a pasta que ele disse, um nome aleatório e a extensão do tipo
//!   **detectado**. O nome que o cliente mandou nunca chega ao disco. Uma
//!   chave com outra forma não existe, venha de onde vier: `..` não passa.
//! - **O destino** é o `TITAN_ARQUIVOS` do servidor: `disco:/caminho` ou
//!   `s3://balde?endpoint=https://...` ([`Destino`]).
//! - **A requisição que falha não deixa arquivo**: o que `guarda` gravou
//!   some, como a transação do banco; e o que `apaga` manda apagar só some
//!   se ela der certo.
//! - **Servir não executa nada** ([`serve`]): só imagem e PDF abrem no
//!   navegador, com `nosniff` e uma CSP que não deixa carregar nem rodar
//!   nada; o resto é anexo, com um nome escapado.

mod disco;
mod s3;

use std::path::PathBuf;
use std::sync::OnceLock;

use titan_runtime::Erro;
use titan_web::{Arquivo, Resposta};

/// Quanto `arquivos.le` lê de um arquivo de texto.
const LIMITE_DA_LEITURA: usize = 64 * 1024 * 1024;

// ---- O destino -------------------------------------------------------------

/// Onde os arquivos ficam, do `TITAN_ARQUIVOS`.
#[derive(Debug, Clone, PartialEq)]
pub enum Destino {
    Disco(PathBuf),
    S3(s3::Balde),
}

static DESTINO: OnceLock<Destino> = OnceLock::new();

impl Destino {
    /// Lê `disco:/caminho` ou `s3://balde?endpoint=...&regiao=...&prefixo=...`
    /// (a chave de acesso vem de `TITAN_S3_CHAVE` e `TITAN_S3_SEGREDO`).
    pub fn de_texto(texto: &str, variavel: impl Fn(&str) -> Option<String>) -> Result<Destino, String> {
        const FORMAS: &str = "`disco:/caminho` ou `s3://balde?endpoint=https://...`";
        if let Some(caminho) = texto.strip_prefix("disco:") {
            if caminho.trim().is_empty() {
                return Err("TITAN_ARQUIVOS: falta o caminho depois de `disco:`.".to_string());
            }
            return Ok(Destino::Disco(PathBuf::from(caminho)));
        }
        if let Some(resto) = texto.strip_prefix("s3://") {
            return s3::Balde::de_texto(resto, variavel).map(Destino::S3);
        }
        Err(format!("TITAN_ARQUIVOS é {FORMAS}, e não {texto:?}."))
    }

    fn do_ambiente() -> Result<Destino, String> {
        match std::env::var("TITAN_ARQUIVOS") {
            Ok(texto) if !texto.trim().is_empty() => {
                Destino::de_texto(texto.trim(), |nome| std::env::var(nome).ok().filter(|v| !v.is_empty()))
            }
            _ => Err("este programa guarda arquivos: diga onde em TITAN_ARQUIVOS, como \
                      `disco:/var/lib/meu-app/arquivos` ou `s3://balde?endpoint=https://...`."
                .to_string()),
        }
    }
}

/// O servidor gerado chama isto ao subir: a configuração errada, a pasta em
/// que não dá para gravar e o balde que não existe aparecem ali, e não no
/// primeiro envio.
pub async fn prepara() -> Result<(), String> {
    let destino = Destino::do_ambiente()?;
    match &destino {
        Destino::Disco(raiz) => disco::prepara(raiz).await?,
        Destino::S3(balde) => balde.confere().await?,
    }
    let _ = DESTINO.set(destino);
    Ok(())
}

/// O destino do processo (fora de um servidor, lido na primeira vez).
fn destino() -> Result<&'static Destino, Erro> {
    if let Some(d) = DESTINO.get() {
        return Ok(d);
    }
    let lido = Destino::do_ambiente().map_err(Erro::novo)?;
    Ok(DESTINO.get_or_init(|| lido))
}

impl Destino {
    async fn grava(&self, chave: &str, a: &Arquivo) -> Result<(), String> {
        match self {
            Destino::Disco(raiz) => disco::grava(raiz, chave, a.caminho()).await,
            Destino::S3(b) => b.grava(chave, a.caminho(), a.tamanho(), a.tipo()).await,
        }
    }

    /// O corpo e o tamanho; `None` se o arquivo não existe.
    async fn abre(&self, chave: &str) -> Result<Option<(titan_web::axum::body::Body, u64)>, String> {
        match self {
            Destino::Disco(raiz) => disco::abre(raiz, chave).await,
            Destino::S3(b) => b.abre(chave).await,
        }
    }

    /// Apagar o que não existe não é erro.
    async fn apaga(&self, chave: &str) -> Result<(), String> {
        match self {
            Destino::Disco(raiz) => disco::apaga(raiz, chave).await,
            Destino::S3(b) => b.apaga(chave).await,
        }
    }
}

// ---- Os tipos --------------------------------------------------------------

/// Cada tipo que o servidor detecta (`titan_web::arquivo::TIPOS`): a
/// extensão na chave, se abre no navegador, e as extensões com que o
/// download pode sair (as outras ganham a do tipo: um `.html` detectado como
/// texto não volta a ser `.html` no computador de quem baixa).
struct Tipo {
    tipo: &'static str,
    extensao: &'static str,
    abre: bool,
    nomes: &'static [&'static str],
}

const TIPOS: &[Tipo] = &[
    Tipo { tipo: "image/png", extensao: "png", abre: true, nomes: &["png"] },
    Tipo { tipo: "image/jpeg", extensao: "jpg", abre: true, nomes: &["jpg", "jpeg"] },
    Tipo { tipo: "image/gif", extensao: "gif", abre: true, nomes: &["gif"] },
    Tipo { tipo: "image/webp", extensao: "webp", abre: true, nomes: &["webp"] },
    Tipo { tipo: "image/avif", extensao: "avif", abre: true, nomes: &["avif"] },
    Tipo { tipo: "image/heic", extensao: "heic", abre: false, nomes: &["heic", "heif"] },
    Tipo { tipo: "application/pdf", extensao: "pdf", abre: true, nomes: &["pdf"] },
    Tipo {
        tipo: "application/zip",
        extensao: "zip",
        abre: false,
        nomes: &["zip", "docx", "xlsx", "pptx", "odt", "ods", "odp", "epub"],
    },
    Tipo { tipo: "application/gzip", extensao: "gz", abre: false, nomes: &["gz", "tgz"] },
    Tipo { tipo: "video/mp4", extensao: "mp4", abre: false, nomes: &["mp4", "m4v", "m4a", "mov"] },
    Tipo { tipo: "audio/mpeg", extensao: "mp3", abre: false, nomes: &["mp3"] },
    Tipo {
        tipo: "text/plain",
        extensao: "txt",
        abre: false,
        nomes: &["txt", "csv", "tsv", "md", "json", "ofx", "log", "yaml", "yml", "toml", "ini"],
    },
    Tipo { tipo: "application/octet-stream", extensao: "bin", abre: false, nomes: &["bin"] },
];

fn tipo_da_chave(chave: &str) -> &'static Tipo {
    let extensao = chave.rsplit('.').next().unwrap_or("");
    TIPOS
        .iter()
        .find(|t| t.extensao == extensao)
        .unwrap_or(&TIPOS[TIPOS.len() - 1])
}

// ---- A chave ---------------------------------------------------------------

/// Um pedaço de pasta: letras minúsculas sem acento, dígitos, `-` e `_`.
fn pedaco_valido(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 64
        && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

fn pasta_valida(pasta: &str) -> bool {
    pasta.len() <= 200 && pasta.split('/').all(pedaco_valido)
}

/// Uma chave que [`guarda`] poderia ter dado: `pasta/<32 hexadecimais>.ext`.
/// Só ela chega ao destino, e por isso `..`, `/` no começo ou um nome do
/// sistema nunca chegam.
fn chave_valida(chave: &str) -> bool {
    let Some((pasta, arquivo)) = chave.rsplit_once('/') else {
        return false;
    };
    let Some((nome, extensao)) = arquivo.split_once('.') else {
        return false;
    };
    pasta_valida(pasta)
        && nome.len() == 32
        && nome.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && TIPOS.iter().any(|t| t.extensao == extensao)
}

fn chave_nova(pasta: &str, tipo: &str) -> Result<String, Erro> {
    if !pasta_valida(pasta) {
        return Err(Erro::novo(format!(
            "arquivos.guarda: a pasta {pasta:?} só pode ter letras minúsculas sem acento, dígitos, \
             '-' e '_', com '/' entre as partes, como \"recibos/2026\"."
        )));
    }
    let mut aleatorio = [0u8; 16];
    getrandom::fill(&mut aleatorio).map_err(|e| Erro::novo(format!("arquivos.guarda: {e}")))?;
    let nome: String = aleatorio.iter().map(|b| format!("{b:02x}")).collect();
    let extensao = TIPOS.iter().find(|t| t.tipo == tipo).map_or("bin", |t| t.extensao);
    Ok(format!("{pasta}/{nome}.{extensao}"))
}

// ---- A capability ----------------------------------------------------------

/// `arquivos.guarda(a, pasta)`: guarda o arquivo enviado e devolve a chave.
/// Se a requisição falhar depois, o arquivo guardado some.
pub async fn guarda(a: &mut Arquivo, pasta: &str) -> Result<String, Erro> {
    let destino = destino()?;
    let chave = chave_nova(pasta, a.tipo())?;
    destino
        .grava(&chave, a)
        .await
        .map_err(|e| Erro::novo(format!("arquivos.guarda: {e}")))?;
    let desfeita = chave.clone();
    titan_web::ao_fim::se_desfizer(async move {
        if let Err(e) = destino.apaga(&desfeita).await {
            titan_web::registra_aviso(&format!("o arquivo '{desfeita}' de uma requisição desfeita ficou guardado: {e}"));
        }
    });
    Ok(chave)
}

/// `arquivos.apaga(chave)`: apaga o arquivo, quando a requisição der certo.
/// Um arquivo que não existe não é erro.
pub async fn apaga(chave: &str) -> Result<(), Erro> {
    if !chave_valida(chave) {
        return Err(Erro::novo(format!("arquivos.apaga: {chave:?} não é uma chave de arquivos.guarda.")));
    }
    let destino = destino()?;
    let chave = chave.to_string();
    let depois = titan_web::ao_fim::se_confirmar({
        let chave = chave.clone();
        async move {
            if let Err(e) = destino.apaga(&chave).await {
                titan_web::registra_aviso(&format!("não deu para apagar o arquivo '{chave}': {e}"));
            }
        }
    });
    // Fora de uma requisição (as sementes, uma tarefa), apaga agora.
    if !depois {
        destino.apaga(&chave).await.map_err(|e| Erro::novo(format!("arquivos.apaga: {e}")))?;
    }
    Ok(())
}

/// `arquivos.le(chave)`: o conteúdo de um arquivo de texto; `nil` se ele não
/// existe ou não é UTF-8.
pub async fn le(chave: &str) -> Result<Option<String>, Erro> {
    if !chave_valida(chave) {
        return Ok(None);
    }
    let falha = |e: String| Erro::novo(format!("arquivos.le: {e}"));
    let Some((corpo, _)) = destino()?.abre(chave).await.map_err(falha)? else {
        return Ok(None);
    };
    let bytes = titan_web::axum::body::to_bytes(corpo, LIMITE_DA_LEITURA)
        .await
        .map_err(|e| falha(format!("não deu para ler '{chave}' inteiro: {e}")))?;
    Ok(String::from_utf8(bytes.to_vec()).ok())
}

/// `arquivos.serve(chave, nome)`: a resposta com o arquivo, ou 404. `nome` é
/// o do download (o `a:nome()` que o cliente mandou serve: aqui ele é
/// escapado, e a extensão, conferida).
pub async fn serve(chave: &str, nome: &str) -> Result<Resposta, Erro> {
    if !chave_valida(chave) {
        return Ok(titan_web::nao_encontrado());
    }
    // O conteúdo de uma chave nunca muda: ela é a própria versão. O navegador
    // que já tem o arquivo recebe 304, sem ler o destino (o controlador já
    // disse que este usuário pode vê-lo).
    let etag = format!("\"{chave}\"");
    let tipo = tipo_da_chave(chave);
    let mut r = if titan_web::sessao::ja_tem(&etag) {
        titan_web::status(304)
    } else {
        let falha = |e: String| Erro::novo(format!("arquivos.serve: {e}"));
        let Some((corpo, tamanho)) = destino()?.abre(chave).await.map_err(falha)? else {
            return Ok(titan_web::nao_encontrado());
        };
        Resposta::em_pedacos(200, tipo.tipo, corpo, tamanho)
    };
    let mut define = |n: &str, v: &str| titan_web::resposta_define_cabecalho(&mut r, n, v);
    define("etag", &etag);
    define("content-disposition", &disposicao(tipo, nome));
    define("x-content-type-options", "nosniff");
    // Nada carrega nem roda a partir do arquivo. O `sandbox` fica fora do
    // PDF: com ele, o leitor do Chrome não abre.
    define(
        "content-security-policy",
        if tipo.tipo == "application/pdf" {
            "default-src 'none'; object-src 'self'; style-src 'unsafe-inline'; frame-ancestors 'none'"
        } else {
            "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; sandbox"
        },
    );
    // O conteúdo de uma chave não muda, mas quem pode vê-lo, sim: o
    // navegador guarda e pergunta de novo; um cache no meio não guarda.
    define("cache-control", "private, no-cache");
    Ok(r)
}

/// O `Content-Disposition`: `inline` para o que o navegador abre sem
/// executar, anexo para o resto; o nome em ASCII para os clientes antigos e
/// em UTF-8 (RFC 6266) para os outros.
fn disposicao(tipo: &Tipo, nome: &str) -> String {
    let nome = nome_do_download(tipo, nome);
    let ascii: String = nome
        .chars()
        .map(|c| if c.is_ascii_graphic() && !matches!(c, '"' | '\\' | '%') || c == ' ' { c } else { '_' })
        .collect();
    let utf8: String = nome
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect();
    let como = if tipo.abre { "inline" } else { "attachment" };
    format!("{como}; filename=\"{ascii}\"; filename*=UTF-8''{utf8}")
}

/// O nome com que o arquivo é baixado: sem caminho, sem controle nem marca
/// de direção (o `gpj.exe` escrito ao contrário), e com uma extensão do
/// tipo.
fn nome_do_download(tipo: &Tipo, nome: &str) -> String {
    let ultimo = nome.rsplit(['/', '\\']).next().unwrap_or("");
    let limpo: String = ultimo
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'))
        .take(150)
        .collect();
    let limpo = limpo.trim().trim_matches('.').trim();
    let limpo = if limpo.is_empty() { "arquivo" } else { limpo };
    let tem = limpo
        .rsplit_once('.')
        .is_some_and(|(_, e)| tipo.nomes.contains(&e.to_ascii_lowercase().as_str()));
    if tem { limpo.to_string() } else { format!("{limpo}.{}", tipo.extensao) }
}

#[cfg(test)]
mod tests;
