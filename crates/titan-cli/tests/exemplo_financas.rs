//! O exemplo `examples/web/financas` (T198): os testes dele, escritos em Titan,
//! passam com o framework de agora. No navegador e nos três bancos, quem confere
//! é o `e2e/financas/rodar.sh`.

use std::path::Path;
use std::process::Command;

fn copia(de: &Path, para: &Path) {
    std::fs::create_dir_all(para).expect("pasta");
    for entrada in std::fs::read_dir(de).expect("lê a pasta") {
        let entrada = entrada.expect("entrada");
        let nome = entrada.file_name();
        // O que o build deixa no exemplo não vai.
        if [".titan", "build", "financas"].iter().any(|n| nome == *n) {
            continue;
        }
        let destino = para.join(&nome);
        if entrada.file_type().expect("tipo").is_dir() {
            copia(&entrada.path(), &destino);
        } else {
            std::fs::copy(entrada.path(), destino).expect("copia");
        }
    }
}

#[test]
fn exemplo_financas_os_testes_em_titan_passam() {
    let dir = std::env::temp_dir().join(format!("titan-exemplo-financas-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copia(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/web/financas"), &dir);

    let saida = Command::new(env!("CARGO_BIN_EXE_titan"))
        .arg("testar")
        .current_dir(&dir)
        .env("TITAN_TARGET_DIR", Path::new(env!("CARGO_TARGET_TMPDIR")).join("titan-alvo"))
        .output()
        .expect("titan testar");
    let (texto, erros) = (String::from_utf8_lossy(&saida.stdout), String::from_utf8_lossy(&saida.stderr));
    assert!(saida.status.success(), "{texto}\n{erros}");
    // Os modelos batem com as migrações, e nada do código gerado reclama.
    assert!(!erros.contains("aviso") && !erros.contains("warning"), "{erros}");

    // T195: só entram as versões do `Cargo.lock` do framework, que são as
    // testadas e as que a auditoria confere.
    let versoes = |lock: &Path| -> Vec<String> {
        let texto = std::fs::read_to_string(lock).expect("o Cargo.lock");
        let pacotes = texto.split("[[package]]").skip(1);
        pacotes.map(|p| p.lines().filter(|l| l.starts_with("name = ") || l.starts_with("version = ")).collect()).collect()
    };
    let do_framework = versoes(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"));
    let de_fora: Vec<String> = versoes(&dir.join("build/financas-testes/Cargo.lock"))
        .into_iter()
        .filter(|p| !p.contains("\"financas-testes\"") && !do_framework.contains(p))
        .collect();
    assert!(de_fora.is_empty(), "fora do Cargo.lock do framework: {de_fora:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
