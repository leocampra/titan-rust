//! O que o programa deixa para depois da resposta: as tarefas e os e-mails.

use std::path::PathBuf;

use titan_json::serde;

/// O record `teste.Email`: o que o `email.envia` mandaria.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(crate = "titan_json::serde")]
pub struct Email {
    pub para: String,
    pub assunto: String,
    pub texto: String,
    pub html: Option<String>,
    /// Os endereços do texto, na ordem. Os deste programa vêm só com o
    /// caminho, prontos para o `n:abre`.
    #[serde(default)]
    pub links: Vec<String>,
}

/// `teste.roda_tarefas()`: roda o que está na fila, e o que essas tarefas
/// puserem, e devolve quantas foram. A que falha para o teste.
pub async fn roda_tarefas() -> i64 {
    let roda = crate::parte(|p| p.tarefas, "teste.roda_tarefas: o programa não tem um bloco `tarefas`.");
    match roda().await {
        Ok(n) => n,
        Err(e) => titan_runtime::abortar(&format!("teste.roda_tarefas: {e}")),
    }
}

/// `teste.emails()`: os que saíram até aqui, na ordem. Os testes rodam com
/// `TITAN_SMTP_URL=log:`, e a saída do processo está num arquivo do
/// corredor: é dali que eles vêm.
pub fn emails() -> Vec<Email> {
    let Some(pasta) = std::env::var_os(crate::PASTA).map(PathBuf::from) else {
        return Vec::new();
    };
    let saida = std::fs::read(pasta.join(crate::corredor::SAIDA)).unwrap_or_default();
    da_saida(&String::from_utf8_lossy(&saida))
}

fn da_saida(saida: &str) -> Vec<Email> {
    saida
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v["nivel"] == "email")
        .filter_map(|v| serde_json::from_value::<Email>(v).ok())
        .map(|e| Email { links: links(&e.texto), ..e })
        .collect()
}

fn links(texto: &str) -> Vec<String> {
    texto
        .split_whitespace()
        .filter(|p| p.starts_with("http://") || p.starts_with("https://"))
        .map(|p| p.trim_end_matches(['.', ',', ';', ')', '>']))
        .map(|p| p.strip_prefix(crate::URL).filter(|c| c.starts_with('/')).unwrap_or(p).to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_emails_saem_do_log_na_ordem() {
        let saida = "uma linha do print\n\
                     {\"nivel\":\"email\",\"para\":\"a@x.com\",\"assunto\":\"Oi\",\"texto\":\"T\\n1\"}\n\
                     {\"nivel\":\"info\",\"para\":\"b@x.com\"}\n\
                     {\"nivel\":\"email\",\"para\":\"b@x.com\",\"assunto\":\"Olá\",\"texto\":\"2\",\"html\":\"<p>2</p>\"}\n";
        let e = da_saida(saida);
        assert_eq!(e.len(), 2);
        assert_eq!((e[0].para.as_str(), e[0].texto.as_str(), e[0].html.as_deref()), ("a@x.com", "T\n1", None));
        assert_eq!(
            links("Abra http://localhost/c?p=1.2.\nou https://x.com/a, e (http://localhost.outro/b)"),
            ["/c?p=1.2", "https://x.com/a"]
        );
        assert_eq!((e[1].assunto.as_str(), e[1].html.as_deref()), ("Olá", Some("<p>2</p>")));
    }
}
