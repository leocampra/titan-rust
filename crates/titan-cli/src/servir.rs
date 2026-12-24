//! `titan servir` (T132): compila, sobe o servidor e o reinicia quando muda
//! um arquivo que entra no binário: o `.titan`, o template, o CSS, o
//! `titan.toml`, as traduções, as migrações e o que está em `publico/`.
//!
//! A troca só acontece se a nova versão compila: com erro, o servidor
//! antigo segue no ar e o erro aparece no terminal. A observação é por
//! consulta (a cada 300 ms, os tempos de modificação), sem dependência de
//! um observador do sistema de arquivos.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, SystemTime};

/// Os arquivos que disparam a recompilação, com o tempo de modificação e o
/// tamanho.
fn impressao(dir: &Path) -> Vec<(PathBuf, Option<SystemTime>, u64)> {
    let mut arquivos = Vec::new();
    coleta(dir, false, &mut arquivos);
    // O que está nela vai inteiro para o binário (T142).
    coleta(&dir.join("publico"), true, &mut arquivos);
    arquivos.sort();
    arquivos.dedup();
    arquivos
        .into_iter()
        .map(|p| {
            let meta = std::fs::metadata(&p).ok();
            let tempo = meta.as_ref().and_then(|m| m.modified().ok());
            let tamanho = meta.map(|m| m.len()).unwrap_or(0);
            (p, tempo, tamanho)
        })
        .collect()
}

/// Os arquivos de `dir` que entram no binário; com `tudo`, qualquer um.
fn coleta(dir: &Path, tudo: bool, saida: &mut Vec<PathBuf>) {
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    for entrada in entradas.flatten() {
        let caminho = entrada.path();
        let nome = entrada.file_name();
        let nome = nome.to_string_lossy();
        if caminho.is_dir() {
            // O que o próprio build gera não dispara outro build.
            if nome != "build" && nome != "target" && !nome.starts_with('.') {
                coleta(&caminho, tudo, saida);
            }
        } else if tudo || [".titan", ".html", ".css", ".toml"].iter().any(|e| nome.ends_with(e)) {
            saida.push(caminho);
        }
    }
}

/// O que o programa precisa saber do lugar em que roda, e que no
/// desenvolvimento tem uma resposta óbvia (T176, T177): os arquivos numa
/// pasta do projeto e o e-mail no log. O que já está no ambiente vale.
fn padroes(dir: &Path) -> Vec<(&'static str, std::ffi::OsString)> {
    let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    let mut arquivos = std::ffi::OsString::from("disco:");
    arquivos.push(dir.join(".titan").join("arquivos"));
    [("TITAN_ARQUIVOS", arquivos), ("TITAN_SMTP_URL", "log:".into())]
        .into_iter()
        .filter(|(nome, _)| std::env::var_os(nome).is_none())
        .collect()
}

fn sobe(binario: &Path, dir: &Path) -> Result<Child, String> {
    Command::new(binario)
        .envs(padroes(dir))
        .spawn()
        .map_err(|e| format!("não foi possível iniciar '{}': {e}", binario.display()))
}

fn para(filho: &mut Child) {
    let _ = filho.kill();
    let _ = filho.wait();
}

pub fn servir(dir: &Path) -> Result<(), String> {
    let binario = super::construir_rapido(dir)?;
    let mut filho = sobe(&binario, dir)?;
    let mut vista = impressao(dir);
    let mut avisado = false;
    loop {
        std::thread::sleep(Duration::from_millis(300));
        // Uma vez só: o servidor parado segue parado na volta seguinte.
        if !avisado && let Ok(Some(status)) = filho.try_wait() {
            eprintln!("titan: o servidor parou ({status}); salve um arquivo para tentar de novo.");
            avisado = true;
        }
        let agora = impressao(dir);
        if agora == vista {
            continue;
        }
        vista = agora;
        eprintln!("titan: mudou; recompilando…");
        match super::construir_rapido(dir) {
            Ok(novo) => {
                para(&mut filho);
                filho = sobe(&novo, dir)?;
                avisado = false;
            }
            Err(erro) => eprintln!("titan: {erro}\ntitan: o servidor anterior segue no ar."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// O que o ambiente não diz tem um padrão de desenvolvimento, com o
    /// caminho absoluto (o programa pode mudar de pasta).
    #[test]
    fn padroes_do_desenvolvimento() {
        let p = padroes(Path::new("loja"));
        let valor = |nome: &str| p.iter().find(|(n, _)| *n == nome).map(|(_, v)| v.to_string_lossy().into_owned());
        if std::env::var_os("TITAN_ARQUIVOS").is_none() {
            let v = valor("TITAN_ARQUIVOS").expect("padrão");
            assert!(v.starts_with("disco:/") && v.ends_with("/loja/.titan/arquivos"), "{v}");
        }
        if std::env::var_os("TITAN_SMTP_URL").is_none() {
            assert_eq!(valor("TITAN_SMTP_URL").as_deref(), Some("log:"));
        }
    }

    /// Tudo o que entra no binário, e nada do que o build ou o programa
    /// gravam: um banco vigiado recompilaria sem parar. A pasta de cima se
    /// chamar `publico` não muda nada.
    #[test]
    fn vigia_o_que_entra_no_binario() {
        let raiz = std::env::temp_dir().join(format!("titan-servir-vigia-{}", std::process::id()));
        let dir = raiz.join("publico");
        let _ = std::fs::remove_dir_all(&raiz);
        for caminho in [
            "titan.toml",
            "src/app.titan",
            "src/inicio.html",
            "src/ui/cartao.css",
            "traducoes/en.toml",
            "migracoes/0001_inicial.toml",
            "publico/logo.svg",
            "publico/ajuda.html",
            "README.md",
            "app",
            "app.db",
            "build/app/src/main.rs",
            "build/app/Cargo.toml",
            ".titan/arquivos/a.html",
        ] {
            let destino = dir.join(caminho);
            std::fs::create_dir_all(destino.parent().expect("pai")).expect("cria");
            std::fs::write(destino, "x").expect("grava");
        }
        let vistos: Vec<String> = impressao(&dir)
            .into_iter()
            .map(|(p, ..)| p.strip_prefix(&dir).expect("dentro").display().to_string())
            .collect();
        let _ = std::fs::remove_dir_all(&raiz);
        assert_eq!(
            vistos,
            [
                "migracoes/0001_inicial.toml",
                "publico/ajuda.html",
                "publico/logo.svg",
                "src/app.titan",
                "src/inicio.html",
                "src/ui/cartao.css",
                "titan.toml",
                "traducoes/en.toml"
            ]
        );
    }
}
