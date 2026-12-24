//! O navegador de mentira: guarda os cookies e pede as páginas ao programa,
//! dentro do processo.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use titan_json::serde;

use crate::Pedido;

/// O tipo `teste.Navegador`: uma pessoa com o seu aparelho. Dois navegadores
/// são duas sessões.
#[derive(Clone, Debug, Default)]
pub struct Navegador {
    cookies: BTreeMap<String, String>,
    cabecalhos: Vec<(String, String)>,
}

/// O record `teste.Resposta`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(crate = "titan_json::serde")]
pub struct Resposta {
    pub status: i64,
    pub corpo: String,
    /// Para onde a resposta manda (303). O navegador não vai sozinho: quem
    /// escreve o teste confere e abre.
    pub destino: Option<String>,
    /// Os erros por campo de um envio recusado (422).
    pub erros: HashMap<String, String>,
}

/// A última resposta, se foi um erro em JSON (o 422 com os campos, o 400 e o
/// 500 do framework): o corredor a mostra com a falha do teste, que
/// costuma ser consequência dela.
static ULTIMA_RECUSA: Mutex<Option<String>> = Mutex::new(None);

pub(crate) fn ultima_recusa() -> Option<String> {
    ULTIMA_RECUSA.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn recusa(quem: &str, r: &Resposta) -> Option<String> {
    (r.status >= 400 && r.corpo.starts_with('{')).then(|| format!("a última resposta: {} de {quem}\n    {}", r.status, r.corpo))
}

/// `teste.navegador()`: um aparelho novo, sem sessão.
pub fn navegador() -> Navegador {
    Navegador::default()
}

const SEM_SERVIDOR: &str = "teste.navegador: o programa não tem `rotas`, e não há página para abrir.";

impl Navegador {
    /// `n:entra(u.id, u.versao_da_sessao)`: a sessão de quem entrou, sem
    /// passar pela página de entrar.
    pub fn entra(&mut self, usuario: i64, versao: i64) {
        let (nome, valor) = crate::parte(|p| p.entra, SEM_SERVIDOR)(usuario, versao);
        self.cookies.insert(nome, valor);
    }

    /// `n:cabecalho(nome, valor)`: vai em todos os pedidos daqui em diante
    /// (o `Authorization` de uma API, o `Accept-Language`).
    pub fn cabecalho(&mut self, nome: &str, valor: &str) {
        self.cabecalhos.retain(|(n, _)| !n.eq_ignore_ascii_case(nome));
        self.cabecalhos.push((nome.to_string(), valor.to_string()));
    }

    /// `n:abre(caminho)`: um GET, como quem digita o endereço.
    pub async fn abre(&mut self, caminho: &str) -> Resposta {
        self.pede("GET", caminho, None, Vec::new()).await
    }

    /// `n:envia(caminho, campos)`: um formulário por POST.
    pub async fn envia(&mut self, caminho: &str, campos: &mut HashMap<String, String>) -> Resposta {
        self.envia_por("POST", caminho, campos).await
    }

    /// `n:envia_por(metodo, caminho, campos)`: o formulário de uma rota
    /// `put`, `patch` ou `delete`.
    pub async fn envia_por(&mut self, metodo: &str, caminho: &str, campos: &mut HashMap<String, String>) -> Resposta {
        let corpo = formulario(campos);
        self.pede(metodo, caminho, Some("application/x-www-form-urlencoded".to_string()), corpo.into_bytes()).await
    }

    /// `n:envia_json(metodo, caminho, corpo)`: o que o cliente de uma API
    /// manda. O corpo é o de `json.codifica(x)`.
    pub async fn envia_json(&mut self, metodo: &str, caminho: &str, corpo: &str) -> Resposta {
        self.pede(metodo, caminho, Some("application/json".to_string()), corpo.as_bytes().to_vec()).await
    }

    /// `n:envia_arquivo(caminho, campos, campo, arquivo)`: um formulário com
    /// um arquivo do projeto (`testes/foto.png`) no campo `campo`.
    pub async fn envia_arquivo(
        &mut self,
        caminho: &str,
        campos: &mut HashMap<String, String>,
        campo: &str,
        arquivo: &str,
    ) -> Resposta {
        let conteudo = match std::fs::read(arquivo) {
            Ok(c) => c,
            Err(e) => titan_runtime::abortar(&format!("envia_arquivo: não deu para ler '{arquivo}': {e}")),
        };
        let nome = std::path::Path::new(arquivo).file_name().and_then(|n| n.to_str()).unwrap_or("arquivo");
        let (tipo, corpo) = envio(campos, campo, nome, &conteudo);
        self.pede("POST", caminho, Some(tipo), corpo).await
    }

    async fn pede(&mut self, metodo: &str, caminho: &str, tipo: Option<String>, corpo: Vec<u8>) -> Resposta {
        let atende = crate::parte(|p| p.atende, SEM_SERVIDOR);
        let mut cabecalhos = vec![("accept".to_string(), "text/html".to_string())];
        if let Some(tipo) = tipo {
            cabecalhos.push(("content-type".to_string(), tipo));
        }
        if metodo != "GET" {
            // Como o `formulario.js`: o erro de um campo vem na resposta, e
            // não só na página seguinte.
            cabecalhos.push(("x-titan-form".to_string(), "1".to_string()));
        }
        if !self.cookies.is_empty() {
            let cookies: Vec<String> = self.cookies.iter().map(|(n, v)| format!("{n}={v}")).collect();
            cabecalhos.push(("cookie".to_string(), cookies.join("; ")));
        }
        // O que o autor escolheu vale mais do que o de cima.
        cabecalhos.retain(|(n, _)| !self.cabecalhos.iter().any(|(m, _)| m.eq_ignore_ascii_case(n)));
        cabecalhos.extend(self.cabecalhos.iter().cloned());
        let quem = format!("{metodo} {caminho}");
        let pedido = Pedido { metodo: metodo.to_string(), caminho: caminho.to_string(), cabecalhos, corpo };
        match atende(pedido).await {
            Ok((status, cabecalhos, corpo)) => {
                let resposta = self.recebe(status, &cabecalhos, corpo);
                *ULTIMA_RECUSA.lock().unwrap_or_else(|e| e.into_inner()) = recusa(&quem, &resposta);
                resposta
            }
            Err(e) => titan_runtime::abortar(&format!("teste.Navegador: {e}")),
        }
    }

    fn recebe(&mut self, status: u16, cabecalhos: &[(String, String)], corpo: Vec<u8>) -> Resposta {
        let cabecalho = |nome: &str| cabecalhos.iter().find(|(n, _)| n == nome).map(|(_, v)| v.clone());
        for (_, valor) in cabecalhos.iter().filter(|(n, _)| n == "set-cookie") {
            self.guarda_cookie(valor);
        }
        let corpo = String::from_utf8_lossy(&corpo).into_owned();
        // O envio do runtime recebe 204 com o destino no lugar do 303.
        let do_runtime = cabecalho("x-titan-destino");
        Resposta {
            status: if do_runtime.is_some() { 303 } else { i64::from(status) },
            destino: do_runtime.or_else(|| cabecalho("location")),
            erros: if status == 422 { erros_do_corpo(&corpo) } else { HashMap::new() },
            corpo,
        }
    }

    fn guarda_cookie(&mut self, valor: &str) {
        let mut partes = valor.split(';').map(str::trim);
        let Some((nome, conteudo)) = partes.next().and_then(|p| p.split_once('=')) else {
            return;
        };
        if partes.any(|p| p.eq_ignore_ascii_case("max-age=0")) {
            self.cookies.remove(nome);
        } else {
            self.cookies.insert(nome.to_string(), conteudo.to_string());
        }
    }
}

// ---- Os corpos -------------------------------------------------------------------

/// `application/x-www-form-urlencoded`, na ordem do nome dos campos.
fn formulario(campos: &HashMap<String, String>) -> String {
    let ordenados: BTreeMap<&String, &String> = campos.iter().collect();
    ordenados.iter().map(|(k, v)| format!("{}={}", codificado(k), codificado(v))).collect::<Vec<_>>().join("&")
}

fn codificado(texto: &str) -> String {
    let mut out = String::with_capacity(texto.len());
    for b in texto.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(char::from(b)),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `multipart/form-data`: o tipo, com o separador, e o corpo.
fn envio(campos: &HashMap<String, String>, campo: &str, nome: &str, conteudo: &[u8]) -> (String, Vec<u8>) {
    // Um separador que o conteúdo não tem.
    let mut n = 0u32;
    let separador = loop {
        let s = format!("titan-teste-{n}");
        let contido = |bytes: &[u8]| bytes.windows(s.len()).any(|j| j == s.as_bytes());
        if !contido(conteudo) && !campos.values().any(|v| contido(v.as_bytes())) {
            break s;
        }
        n += 1;
    };
    let aspas = |t: &str| t.replace(['"', '\r', '\n'], "_");
    let mut corpo = Vec::new();
    for (k, v) in campos.iter().collect::<BTreeMap<_, _>>() {
        corpo.extend(
            format!("--{separador}\r\ncontent-disposition: form-data; name=\"{}\"\r\n\r\n{v}\r\n", aspas(k)).bytes(),
        );
    }
    corpo.extend(
        format!(
            "--{separador}\r\ncontent-disposition: form-data; name=\"{}\"; filename=\"{}\"\r\ncontent-type: application/octet-stream\r\n\r\n",
            aspas(campo),
            aspas(nome)
        )
        .bytes(),
    );
    corpo.extend(conteudo);
    corpo.extend(format!("\r\n--{separador}--\r\n").bytes());
    (format!("multipart/form-data; boundary={separador}"), corpo)
}

/// Os erros por campo do 422, no formato do framework.
fn erros_do_corpo(corpo: &str) -> HashMap<String, String> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(corpo) else {
        return HashMap::new();
    };
    v.get("erros")
        .and_then(|c| c.as_object())
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guarda_troca_e_apaga_os_cookies() {
        let mut n = navegador();
        let r = n.recebe(200, &[("set-cookie".into(), "titan_sessao=abc; Path=/; HttpOnly".into())], b"oi".to_vec());
        assert_eq!((r.status, r.corpo.as_str(), r.destino, r.erros.len()), (200, "oi", None, 0));
        assert_eq!(n.cookies["titan_sessao"], "abc");
        n.guarda_cookie("titan_sessao=def=; Path=/");
        assert_eq!(n.cookies["titan_sessao"], "def=");
        n.guarda_cookie("titan_sessao=; Path=/; Max-Age=0");
        assert!(n.cookies.is_empty());
    }

    #[test]
    fn a_resposta_diz_o_destino_e_os_erros() {
        let mut n = navegador();
        let r = n.recebe(204, &[("x-titan-destino".into(), "/conta".into())], Vec::new());
        assert_eq!((r.status, r.destino.as_deref()), (303, Some("/conta")));
        assert_eq!(recusa("GET /", &r), None);
        let r = n.recebe(422, &[], br#"{"erros":{"nota":"no m\u00e1ximo 5"}}"#.to_vec());
        assert_eq!((r.status, r.erros["nota"].as_str()), (422, "no máximo 5"));
        assert!(recusa("PUT /x", &r).expect("recusada").starts_with("a última resposta: 422 de PUT /x\n    {\"erros\""));
        let r = n.recebe(303, &[("location".into(), "/entrar".into())], Vec::new());
        assert_eq!((r.status, r.destino.as_deref()), (303, Some("/entrar")));
    }

    #[test]
    fn os_corpos() {
        let campos = HashMap::from([("nome".to_string(), "Ana & Zé".to_string()), ("b".to_string(), "1/2".to_string())]);
        assert_eq!(formulario(&campos), "b=1%2F2&nome=Ana+%26+Z%C3%A9");
        let (tipo, corpo) = envio(&campos, "foto", "a\"b.png", b"\x89PNG titan-teste-0");
        assert_eq!(tipo, "multipart/form-data; boundary=titan-teste-1");
        let texto = String::from_utf8_lossy(&corpo);
        assert!(texto.contains("name=\"nome\"\r\n\r\nAna & Zé\r\n") && texto.contains("filename=\"a_b.png\""), "{texto}");
        assert!(texto.ends_with("titan-teste-0\r\n--titan-teste-1--\r\n"));
    }
}
