//! O destino `disco:/caminho` (T176): uma pasta do servidor, fora do
//! `publico/`. As pastas são `0700` e os arquivos, `0600`: só o servidor os
//! lê, e só pela [`crate::serve`].

use std::path::{Path, PathBuf};

use titan_web::axum::body::Body;

fn cria_pasta(caminho: &Path) -> std::io::Result<()> {
    let mut criar = std::fs::DirBuilder::new();
    criar.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut criar, 0o700);
    criar.create(caminho)
}

/// A pasta existe e dá para gravar nela.
pub(crate) async fn prepara(raiz: &Path) -> Result<(), String> {
    let teste = raiz.join(format!(".teste-{}", std::process::id()));
    cria_pasta(raiz)
        .and_then(|()| std::fs::write(&teste, b""))
        .and_then(|()| std::fs::remove_file(&teste))
        .map_err(|e| format!("TITAN_ARQUIVOS: não dá para gravar em '{}': {e}", raiz.display()))
}

/// O caminho da chave, que já foi conferida (`chave_valida`).
fn caminho(raiz: &Path, chave: &str) -> PathBuf {
    raiz.join(chave)
}

/// Copia para um nome provisório na mesma pasta e troca o nome: quem lê vê o
/// arquivo inteiro ou nada, mesmo se o servidor cair no meio.
pub(crate) async fn grava(raiz: &Path, chave: &str, de: &Path) -> Result<(), String> {
    let destino = caminho(raiz, chave);
    let de = de.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let falha = |e: std::io::Error| format!("não deu para gravar '{}': {e}", destino.display());
        let pasta = destino.parent().unwrap_or(Path::new("."));
        cria_pasta(pasta).map_err(falha)?;
        let nome = destino.file_name().unwrap_or_default().to_string_lossy();
        let provisorio = pasta.join(format!(".{nome}.parte"));
        let r = (|| {
            let mut abrir = std::fs::OpenOptions::new();
            abrir.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut abrir, 0o600);
            let mut f = abrir.open(&provisorio)?;
            std::io::copy(&mut std::fs::File::open(&de)?, &mut f)?;
            f.sync_all()?;
            std::fs::rename(&provisorio, &destino)
        })();
        if r.is_err() {
            let _ = std::fs::remove_file(&provisorio);
        }
        r.map_err(falha)
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(crate) async fn abre(raiz: &Path, chave: &str) -> Result<Option<(Body, u64)>, String> {
    let caminho = caminho(raiz, chave);
    let falha = |e: std::io::Error| format!("não deu para ler '{}': {e}", caminho.display());
    let arquivo = match tokio::fs::File::open(&caminho).await {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(falha(e)),
    };
    let tamanho = arquivo.metadata().await.map_err(falha)?.len();
    Ok(Some((Body::new(titan_rede::Corpo::Arquivo { arquivo, tamanho }), tamanho)))
}

pub(crate) async fn apaga(raiz: &Path, chave: &str) -> Result<(), String> {
    let caminho = caminho(raiz, chave);
    match tokio::fs::remove_file(&caminho).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("não deu para apagar '{}': {e}", caminho.display()))
        }
        _ => Ok(()),
    }
}
