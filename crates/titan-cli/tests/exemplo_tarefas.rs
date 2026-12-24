//! T133: o exemplo `examples/web/tarefas`, construído pela CLI e conferido
//! por HTTP de verdade — CRUD do recurso, validação (422), corpo
//! malformado (400), 404, middleware (401), o estado de volta depois de um
//! 500, a página, `/docs`, `/openapi.json` e `/_titan/saude`.
//!
//! O exemplo é copiado para um diretório temporário: o teste não deixa
//! `build/` nem binário dentro do repositório.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

fn copia(origem: &Path, destino: &Path) {
    std::fs::create_dir_all(destino).expect("cria");
    for entrada in std::fs::read_dir(origem).expect("lê o exemplo").flatten() {
        let nome = entrada.file_name();
        if nome == "build" || nome == "tarefas" {
            continue;
        }
        let alvo = destino.join(&nome);
        if entrada.path().is_dir() {
            copia(&entrada.path(), &alvo);
        } else {
            std::fs::copy(entrada.path(), alvo).expect("copia");
        }
    }
}

struct Servidor(Child, String);

impl Drop for Servidor {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// `(status, corpo)` de uma requisição HTTP/1.1.
fn http(
    endereco: &str,
    metodo: &str,
    caminho: &str,
    cabecalhos: &[&str],
    corpo: &str,
) -> (u16, String) {
    let mut c = std::net::TcpStream::connect(endereco).expect("conecta");
    let mut pedido = format!("{metodo} {caminho} HTTP/1.1\r\nhost: x\r\nconnection: close\r\n");
    for h in cabecalhos {
        pedido.push_str(h);
        pedido.push_str("\r\n");
    }
    if !corpo.is_empty() {
        pedido.push_str(&format!(
            "content-type: application/json\r\ncontent-length: {}\r\n",
            corpo.len()
        ));
    }
    pedido.push_str("\r\n");
    pedido.push_str(corpo);
    c.write_all(pedido.as_bytes()).expect("envia");
    let mut resposta = String::new();
    c.read_to_string(&mut resposta).expect("lê");
    let (cabeca, corpo) = resposta.split_once("\r\n\r\n").expect("resposta HTTP");
    let status = cabeca
        .split(' ')
        .nth(1)
        .and_then(|s| s.parse().ok())
        .expect("status");
    (status, corpo.to_string())
}

#[test]
fn exemplo_tarefas_responde_pelo_http() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("titan-exemplo-tarefas-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copia(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/web/tarefas"),
        &dir,
    );

    let construir = Command::new(env!("CARGO_BIN_EXE_titan"))
        .arg("construir")
        .arg(&dir)
        .env(
            "TITAN_TARGET_DIR",
            Path::new(env!("CARGO_TARGET_TMPDIR")).join("titan-alvo"),
        )
        .output()
        .expect("titan construir");
    assert!(
        construir.status.success(),
        "{}",
        String::from_utf8_lossy(&construir.stderr)
    );

    let mut filho = Command::new(dir.join("tarefas"))
        .env("TITAN_ENDERECO", "127.0.0.1:0")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("sobe o exemplo");
    let mut linha = String::new();
    BufReader::new(filho.stdout.take().expect("stdout"))
        .read_line(&mut linha)
        .expect("linha");
    let endereco = linha
        .trim()
        .strip_prefix("Titan Web ouvindo em http://")
        .expect("endereço")
        .to_string();
    let s = Servidor(filho, endereco);
    let e = s.1.as_str();
    let token = ["authorization: Bearer segredo"];

    assert_eq!(http(e, "GET", "/api/tarefas", &[], ""), (200, "[]".into()));
    assert_eq!(
        http(e, "POST", "/api/tarefas", &[], r#"{"titulo":"comprar pão","etiquetas":["casa"]}"#),
        (201, r#"{"etiquetas":["casa"],"feita":false,"id":1,"prioridade":{"tipo":"Normal"},"titulo":"comprar pão"}"#.into())
    );
    assert_eq!(
        http(e, "POST", "/api/tarefas", &[], r#"{"titulo":"relatório","feita":true,"prioridade":{"tipo":"Alta"},"etiquetas":["trabalho"]}"#).0,
        201
    );
    assert_eq!(
        http(e, "POST", "/api/tarefas", &[], r#"{"titulo":"","etiquetas":["a","b","c","d","e","f"]}"#),
        (422, r#"{"erros":{"etiquetas":"deve ter entre 0 e 5 itens","titulo":"deve ter entre 1 e 80 caracteres"}}"#.into())
    );
    assert_eq!(http(e, "POST", "/api/tarefas", &[], r#"{"titulo":"#).0, 400);

    // A query vira o record `Filtro`, com as regras e o `padrao`.
    let (st, corpo) = http(e, "GET", "/api/tarefas?feita=true", &[], "");
    assert_eq!(st, 200);
    assert!(
        corpo.contains("\"id\":2") && !corpo.contains("\"id\":1"),
        "{corpo}"
    );
    let (_, corpo) = http(e, "GET", "/api/tarefas?etiqueta=casa", &[], "");
    assert!(
        corpo.contains("\"id\":1") && !corpo.contains("\"id\":2"),
        "{corpo}"
    );
    assert_eq!(
        http(e, "GET", "/api/tarefas?limite=0", &[], ""),
        (422, r#"{"erros":{"limite":"deve ser no mínimo 1"}}"#.into())
    );

    assert_eq!(http(e, "GET", "/api/tarefas/9", &[], "").0, 404);
    assert_eq!(http(e, "GET", "/api/tarefas/xyz", &[], "").0, 404);
    let (st, corpo) = http(
        e,
        "PUT",
        "/api/tarefas/1",
        &[],
        r#"{"titulo":"pão e leite","feita":true,"etiquetas":[]}"#,
    );
    assert_eq!(st, 200);
    assert!(
        corpo.contains("\"titulo\":\"pão e leite\"") && corpo.contains("\"feita\":true"),
        "{corpo}"
    );
    assert_eq!(
        http(
            e,
            "PUT",
            "/api/tarefas/9",
            &[],
            r#"{"titulo":"x","etiquetas":[]}"#
        )
        .0,
        404
    );
    let resumo = || http(e, "GET", "/api/resumo", &[], "");
    assert_eq!(
        resumo(),
        (200, r#"{"feitas":2,"pendentes":0,"total":2}"#.into())
    );

    // O grupo `/admin` exige o token; com ele, a falha no meio responde 500
    // e o estado volta ao de antes da requisição.
    assert_eq!(http(e, "POST", "/api/admin/falha/1", &[], "").0, 401);
    let (st, corpo) = http(e, "POST", "/api/admin/falha/1", &token, "");
    assert_eq!(st, 500);
    assert!(
        corpo.starts_with(r#"{"erro":"erro interno","id":"#),
        "{corpo}"
    );
    assert_eq!(resumo().1, r#"{"feitas":2,"pendentes":0,"total":2}"#);

    assert_eq!(
        http(e, "DELETE", "/api/tarefas/1", &[], ""),
        (204, String::new())
    );
    assert_eq!(resumo().1, r#"{"feitas":1,"pendentes":0,"total":1}"#);
    assert_eq!(http(e, "DELETE", "/api/admin/tarefas", &token, "").0, 204);
    assert_eq!(resumo().1, r#"{"feitas":0,"pendentes":0,"total":0}"#);

    let (st, corpo) = http(e, "GET", "/", &[], "");
    assert_eq!(st, 200);
    assert!(corpo.starts_with("<h1>Tarefas</h1>"), "{corpo}");
    assert_eq!(http(e, "GET", "/docs", &[], "").0, 200);
    let (st, corpo) = http(e, "GET", "/openapi.json", &[], "");
    assert_eq!(st, 200);
    for trecho in [
        "\"/api/tarefas/{id}\"",
        "\"Prioridade\"",
        "\"maxLength\": 80",
        "\"/api/admin/tarefas\"",
    ] {
        assert!(corpo.contains(trecho), "faltou {trecho} no OpenAPI");
    }
    assert_eq!(http(e, "GET", "/_titan/saude", &[], "").0, 200);

    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}
