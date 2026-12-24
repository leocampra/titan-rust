//! O cliente dos testes: fala JSON-RPC de verdade com o binário, pela entrada
//! e pela saída dele.

// Cada arquivo de `tests/` usa uma parte.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::{BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

pub struct LspClient {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_id: i64,
    /// Os problemas à mostra em cada arquivo, pelo último
    /// `publishDiagnostics` dele.
    pub problemas: BTreeMap<String, Value>,
}

impl LspClient {
    pub fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_titan-lsp"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("falha ao iniciar o processo titan-lsp");

        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());

        LspClient {
            child,
            stdin: Some(stdin),
            stdout,
            next_id: 1,
            problemas: BTreeMap::new(),
        }
    }

    pub fn write_message(&mut self, body: &Value) {
        let payload = serde_json::to_string(body).unwrap();
        let stdin = self.stdin.as_mut().expect("stdin já foi fechado");
        write!(
            stdin,
            "Content-Length: {}\r\n\r\n{}",
            payload.len(),
            payload
        )
        .unwrap();
        stdin.flush().unwrap();
    }

    /// Lê uma mensagem `Content-Length`-delimitada de stdout — request ou
    /// notification, o framing é o mesmo.
    pub fn read_message(&mut self) -> Value {
        let mut content_length: Option<usize> = None;
        loop {
            let mut line = String::new();
            let mut byte = [0u8; 1];
            loop {
                self.stdout.read_exact(&mut byte).unwrap();
                line.push(byte[0] as char);
                if line.ends_with("\r\n") {
                    break;
                }
            }
            let trimmed = line.trim_end();
            if trimmed.is_empty() {
                break;
            }
            if let Some(value) = trimmed.strip_prefix("Content-Length: ") {
                content_length = Some(value.parse().unwrap());
            }
        }

        let len = content_length.expect("cabeçalho Content-Length ausente");
        let mut buf = vec![0u8; len];
        self.stdout.read_exact(&mut buf).unwrap();
        let mensagem: Value = serde_json::from_slice(&buf).unwrap();
        if mensagem["method"] == "textDocument/publishDiagnostics" {
            let params = &mensagem["params"];
            let uri = params["uri"].as_str().unwrap().to_string();
            self.problemas.insert(uri, params["diagnostics"].clone());
        }
        mensagem
    }

    pub fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.write_message(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }));
        loop {
            let msg = self.read_message();
            if msg.get("id") == Some(&json!(id)) {
                return msg;
            }
            // notification (ex.: window/logMessage) recebida antes da
            // resposta — ignora e continua esperando.
        }
    }

    pub fn notify(&mut self, method: &str, params: Value) {
        self.write_message(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }));
    }

    /// Espera especificamente por uma notificação `textDocument/publishDiagnostics`,
    /// ignorando outras notificações (ex.: `window/logMessage`) no meio do caminho.
    pub fn wait_for_publish_diagnostics(&mut self) -> Value {
        loop {
            let msg = self.read_message();
            if msg.get("method") == Some(&json!("textDocument/publishDiagnostics")) {
                return msg;
            }
        }
    }

    pub fn shutdown_and_exit(&mut self) {
        self.request("shutdown", Value::Null);
        self.notify("exit", Value::Null);
        // `tower-lsp` só encerra o loop de leitura ao ver EOF em stdin —
        // sem fechar aqui, `child.wait()` trava esperando o processo sair.
        self.stdin.take();
        self.child.wait().unwrap();
    }
}
