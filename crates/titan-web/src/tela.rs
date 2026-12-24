//! As telas (Titan Web, T139): a rota `get ... como tela` responde a página
//! desenhada no servidor **e** o que o navegador precisa para montar o
//! componente por cima dela e navegar para as próximas telas sem recarregar.
//!
//! - Na carga normal, o HTML do componente leva, no `<head>`, o envelope
//!   da tela (`<script type="application/json" id="titan-tela">`: o módulo,
//!   o componente e as props) e o `tela.js`, o runtime que monta e navega.
//!   Um template que não é um documento inteiro (sem `<!doctype>`) ganha a
//!   casca mínima de um.
//! - Quando o próprio runtime pede a próxima tela (`Accept:
//!   application/vnd.titan.props+json`), a resposta é só o envelope. Uma
//!   rota que não é tela responde `204` a esse pedido, sem rodar o
//!   controlador, e o navegador faz a carga completa.
//!
//! Nada aqui é inline executável: o envelope é um bloco de dados, que a
//! CSP `default-src 'self'` permite, e o `tela.js` vem da mesma origem.

use axum::Router;

use crate::Resposta;

/// O tipo que o runtime do navegador pede quando navega entre telas.
pub const TIPO_PROPS: &str = "application/vnd.titan.props+json";

/// Onde o servidor serve o cliente (módulos e runtime JS).
pub const PREFIXO_DO_CLIENTE: &str = "/_titan/";

/// O cliente embutido no binário (T139–T142), que o compilador gera como
/// `crate::TITAN_CLIENTE`.
pub struct Cliente {
    /// Os arquivos servidos em [`PREFIXO_DO_CLIENTE`] (os módulos das telas
    /// e das ilhas, o runtime JS e o CSS dos componentes, minificados): o
    /// nome, o nome com o hash do conteúdo e o conteúdo. Pelo nome com hash
    /// o cache é imutável; pelo nome simples, o navegador confere a cada uso
    /// (ETag).
    pub arquivos: &'static [(&'static str, &'static str, &'static str)],
    /// O que vai no `<head>` de toda página desenhada por um componente: o
    /// `<link>` do CSS e o importmap, que leva cada import ao nome com hash.
    pub cabeca: &'static str,
    /// A fonte que a CSP das páginas libera para o importmap, que é inline:
    /// `'sha256-...'` do bloco exato. Vazio sem importmap.
    pub script_inline: &'static str,
    /// Por módulo de tela: o que mais vai no `<head>` (o `tela.js` e os
    /// `modulepreload` do que a tela importa).
    pub telas: &'static [(&'static str, &'static str)],
    /// `publico/`, servido em `/publico/`: o caminho, a ETag e o conteúdo.
    pub publico: &'static [(&'static str, &'static str, &'static [u8])],
    /// O `<script>` do `formulario.js` (T164), que vai só no `<head>` das
    /// páginas com um `<form data-titan-form>`: a página sem formulário
    /// continua sem JavaScript. Vazio num programa sem formulário de
    /// alteração.
    pub formulario: &'static str,
}

impl Cliente {
    /// O cliente vazio: um servidor sem tela, ilha, CSS nem `publico/`.
    pub const VAZIO: Cliente =
        Cliente { arquivos: &[], cabeca: "", script_inline: "", telas: &[], publico: &[], formulario: "" };

    /// A CSP das páginas com importmap; `None` deixa a padrão.
    fn csp(&self) -> Option<String> {
        (!self.script_inline.is_empty()).then(|| crate::servidor::csp_com_script(self.script_inline))
    }
}

/// O envelope de uma tela: o módulo (relativo a [`PREFIXO_DO_CLIENTE`]), o
/// componente e as props.
fn envelope<T: titan_json::serde::Serialize + ?Sized>(modulo: &str, componente: &str, props: &T) -> String {
    // T184: num programa com traduções, o navegador desenha no idioma em que
    // o servidor desenhou.
    let idioma = crate::idioma::do_navegador()
        .map(|i| format!(",\"idioma\":{}", titan_json::codifica(i)))
        .unwrap_or_default();
    format!(
        "{{\"modulo\":{},\"componente\":{},\"props\":{}{idioma}}}",
        titan_json::codifica(modulo),
        titan_json::codifica(componente),
        titan_json::codifica(props)
    )
}

/// O JSON dentro de um `<script>`: `<` vira `\u003c`, para nenhum texto do
/// usuário fechar o bloco (`</script>`) nem abrir comentário (`<!--`). `>`
/// e `&` vão junto, por garantia. Dentro de uma string JSON as três trocas
/// dão o mesmo valor; fora delas, esses caracteres não aparecem.
fn json_no_html(json: &str) -> String {
    json.replace('<', "\\u003c").replace('>', "\\u003e").replace('&', "\\u0026")
}

/// O que vai no `<head>` da página de uma tela, depois da cabeça comum:
/// o envelope, o `tela.js` e as pré-cargas do módulo.
fn cabeca(envelope: &str, modulo: &str, cliente: &Cliente) -> String {
    let runtime = match cliente.telas.iter().find(|(m, _)| *m == modulo) {
        Some((_, extra)) => (*extra).to_string(),
        None => format!("<script type=\"module\" src=\"{PREFIXO_DO_CLIENTE}titan/tela.js\"></script>"),
    };
    format!(
        "{}<script type=\"application/json\" id=\"titan-tela\">{}</script>{runtime}",
        cliente.cabeca,
        json_no_html(envelope)
    )
}

fn posicao_sem_caixa(texto: &str, agulha: &str) -> Option<usize> {
    texto.to_ascii_lowercase().find(agulha)
}

/// `cabeca` dentro do `<head>` de um documento inteiro (antes do `</head>`,
/// ou num `<head>` novo antes do `<body>`). `None` para um fragmento. O
/// texto do usuário chega escapado do template, então um `</head>` no HTML
/// é sempre a tag de verdade.
fn no_head(html: &str, cabeca: &str) -> Option<String> {
    if let Some(i) = posicao_sem_caixa(html, "</head>") {
        return Some(format!("{}{cabeca}{}", &html[..i], &html[i..]));
    }
    let inicio = html.trim_start().get(..9).map(str::to_ascii_lowercase).unwrap_or_default();
    if (inicio.starts_with("<!doctype") || inicio.starts_with("<html"))
        && let Some(i) = posicao_sem_caixa(html, "<body")
    {
        return Some(format!("{}<head>{cabeca}</head>{}", &html[..i], &html[i..]));
    }
    None
}

/// A página desenhada por um componente numa rota que não é tela: um
/// documento inteiro ganha no `<head>` o que o cliente pede (o CSS dos
/// componentes); um fragmento sai como está, com o idioma antes se ele tem
/// uma ilha (T184).
pub fn pagina(html: &str, cliente: &Cliente) -> Resposta {
    if cliente.cabeca.is_empty() {
        return crate::html(html);
    }
    let com_formulario;
    let cabeca = if !cliente.formulario.is_empty() && html.contains(" data-titan-form=\"") {
        com_formulario = format!("{}{}", cliente.cabeca, cliente.formulario);
        com_formulario.as_str()
    } else {
        cliente.cabeca
    };
    // T184: a ilha desta página monta no idioma dela.
    let idioma = match crate::idioma::do_navegador() {
        Some(idioma) if html.contains("<titan-ilha ") => format!("<meta name=\"titan-idioma\" content=\"{idioma}\">"),
        _ => String::new(),
    };
    match no_head(html, &format!("{idioma}{cabeca}")) {
        Some(doc) => com_csp(crate::html(&doc), cliente),
        // No começo de um fragmento, o navegador põe o `<meta>` no `<head>`.
        None => crate::html(&format!("{idioma}{html}")),
    }
}

fn com_csp(mut resposta: Resposta, cliente: &Cliente) -> Resposta {
    if let Some(csp) = cliente.csp() {
        resposta.define("content-security-policy", &csp);
    }
    resposta
}

/// A página de uma tela: o HTML do componente com o CSS, o importmap, o
/// envelope e o runtime no `<head>`. Um fragmento ganha a casca de um
/// documento.
pub fn pagina_da_tela(html: &str, envelope: &str, modulo: &str, cliente: &Cliente) -> String {
    let cabeca = cabeca(envelope, modulo, cliente);
    if let Some(doc) = no_head(html, &cabeca) {
        return doc;
    }
    format!(
        "<!doctype html>\n<html lang=\"{}\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">{cabeca}</head>\
         <body>{html}</body></html>",
        crate::idioma::atual()
    )
}

/// A resposta de uma tela: o envelope, se o runtime pediu (`html` é
/// `None`), ou a página. As duas variam com o `Accept`.
pub fn tela<T: titan_json::serde::Serialize>(
    (props, html): (T, Option<String>),
    modulo: &str,
    componente: &str,
    cliente: &Cliente,
) -> Resposta {
    let envelope = envelope(modulo, componente, &props);
    let mut resposta = match html {
        None => Resposta::nova(200, TIPO_PROPS, envelope),
        Some(html) => com_csp(
            Resposta::nova(200, "text/html; charset=utf-8", pagina_da_tela(&html, &envelope, modulo, cliente)),
            cliente,
        ),
    };
    resposta.define("vary", "accept");
    resposta
}

/// [`tela`] de um controlador que devolve `X?`: `nil` é 404.
pub fn tela_opcional<T: titan_json::serde::Serialize>(
    valor: Option<(T, Option<String>)>,
    modulo: &str,
    componente: &str,
    cliente: &Cliente,
) -> Resposta {
    match valor {
        Some(v) => tela(v, modulo, componente, cliente),
        None => crate::nao_encontrado(),
    }
}

/// A resposta de uma rota que não é tela quando o runtime pede uma:
/// `204`, e o navegador carrega a página inteira.
pub fn navegacao_completa() -> Resposta {
    let mut resposta = Resposta::vazia(204);
    resposta.define("vary", "accept");
    resposta
}

/// Acrescenta às rotas o cliente, servido em [`PREFIXO_DO_CLIENTE`] (os
/// módulos gerados, o runtime JS e o CSS), e o `publico/`, em `/publico/`,
/// tudo embutido no binário. Caminho que não está na tabela é 404.
pub fn com_cliente(rotas: Router, cliente: &'static Cliente) -> Router {
    let arquivos = cliente.arquivos;
    let publico = cliente.publico;
    rotas
        .route(
            "/_titan/{*caminho}",
            axum::routing::get(
                move |axum::extract::Path(caminho): axum::extract::Path<String>, pedido: axum::http::HeaderMap| async move {
                    if let Some((_, versao, conteudo)) = arquivos.iter().find(|(_, versao, _)| *versao == caminho) {
                        // O nome tem o hash do conteúdo: nunca muda.
                        let mut r = Resposta::nova(200, tipo_do_arquivo(versao), *conteudo);
                        r.define("cache-control", "public, max-age=31536000, immutable");
                        return r;
                    }
                    match arquivos.iter().find(|(nome, _, _)| *nome == caminho) {
                        Some((nome, versao, conteudo)) => {
                            estatico(&pedido, tipo_do_arquivo(nome), versao, conteudo.as_bytes())
                        }
                        None => crate::nao_encontrado(),
                    }
                },
            ),
        )
        .route(
            "/publico/{*caminho}",
            axum::routing::get(
                move |axum::extract::Path(caminho): axum::extract::Path<String>, pedido: axum::http::HeaderMap| async move {
                    match publico.iter().find(|(nome, _, _)| *nome == caminho) {
                        Some((nome, etag, conteudo)) => estatico(&pedido, tipo_do_arquivo(nome), etag, conteudo),
                        None => crate::nao_encontrado(),
                    }
                },
            ),
        )
}

/// Um arquivo sem hash no nome: `no-cache` com ETag, e `304` quando o
/// navegador já tem a mesma versão.
fn estatico(pedido: &axum::http::HeaderMap, tipo: &str, versao: &str, conteudo: &[u8]) -> Resposta {
    let etag = format!("\"{versao}\"");
    let igual = pedido
        .get(axum::http::header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|e| e.trim() == etag || e.trim() == "*"));
    let mut r = if igual { Resposta::vazia(304) } else { Resposta::nova(200, tipo, conteudo.to_vec()) };
    r.define("etag", &etag);
    r.define("cache-control", "no-cache");
    r
}

/// O `content-type` pela extensão do arquivo.
pub fn tipo_do_arquivo(nome: &str) -> &'static str {
    let extensao = nome.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match extensao.as_str() {
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "html" | "htm" => "text/html; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "txt" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "pdf" => "application/pdf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEM_CSS: Cliente = Cliente::VAZIO;
    const COM_CSS: Cliente = Cliente { cabeca: "<link rel=\"stylesheet\" href=\"/_titan/estilo.css\">", ..Cliente::VAZIO };

    #[test]
    fn o_envelope_nao_fecha_o_script() {
        let env = envelope("app.js", "Pagina", &vec!["</script><script>alert(1)</script>", "<!-- & -->"]);
        let pagina = pagina_da_tela("<p>x</p>", &env, "app.js", &SEM_CSS);
        assert_eq!(pagina.matches("</script>").count(), 2, "{pagina}");
        assert!(!pagina.contains("<!--"), "{pagina}");
        assert!(pagina.contains("\\u003c/script\\u003e\\u003cscript\\u003ealert(1)"), "{pagina}");
        // E o valor continua o mesmo para quem lê o JSON.
        let json = &pagina[pagina.find("{\"modulo\"").unwrap()..pagina.find("</script>").unwrap()];
        let lido: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(lido["props"][0], "</script><script>alert(1)</script>");
        assert_eq!(lido["props"][1], "<!-- & -->");
    }

    #[test]
    fn a_cabeca_vai_no_head_ou_ganha_uma_casca() {
        let env = envelope("m.js", "C", &1);
        let doc = pagina_da_tela("<!DOCTYPE html><html><HEAD><title>t</title></HEAD><body>c</body></html>", &env, "m.js", &SEM_CSS);
        assert!(doc.starts_with("<!DOCTYPE html><html><HEAD><title>t</title><script type=\"application/json\" id=\"titan-tela\">"), "{doc}");
        assert!(doc.ends_with("</script></HEAD><body>c</body></html>"), "{doc}");
        let sem_head = pagina_da_tela("<!doctype html><html><body>c</body></html>", &env, "m.js", &SEM_CSS);
        assert!(sem_head.starts_with("<!doctype html><html><head><script"), "{sem_head}");
        assert!(sem_head.ends_with("</script></head><body>c</body></html>"), "{sem_head}");
        let fragmento = pagina_da_tela("<main>c</main>", &env, "m.js", &COM_CSS);
        assert!(fragmento.starts_with("<!doctype html>\n<html lang=\"pt-BR\"><head><meta charset=\"utf-8\">"), "{fragmento}");
        assert!(fragmento.ends_with("</head><body><main>c</main></body></html>"), "{fragmento}");
        // O CSS vai antes do envelope.
        assert!(fragmento.contains("initial-scale=1\"><link rel=\"stylesheet\" href=\"/_titan/estilo.css\"><script"), "{fragmento}");
    }

    #[test]
    fn a_pagina_de_um_componente_leva_o_css_so_se_for_documento() {
        let corpo = |r: Resposta| String::from_utf8(r.corpo().to_vec()).unwrap();
        let doc = "<!doctype html><html><head><title>t</title></head><body>c</body></html>";
        assert_eq!(
            corpo(pagina(doc, &COM_CSS)),
            "<!doctype html><html><head><title>t</title><link rel=\"stylesheet\" href=\"/_titan/estilo.css\"></head><body>c</body></html>"
        );
        assert_eq!(corpo(pagina(doc, &SEM_CSS)), doc);
        assert_eq!(corpo(pagina("<p>c</p>", &COM_CSS)), "<p>c</p>");
    }

    #[test]
    fn tela_responde_o_envelope_ou_a_pagina() {
        let r = tela((3, None), "m.js", "C", &SEM_CSS);
        assert_eq!(r.cabecalho("content-type"), Some(TIPO_PROPS));
        assert_eq!(r.cabecalho("vary"), Some("accept"));
        assert_eq!(r.corpo(), b"{\"modulo\":\"m.js\",\"componente\":\"C\",\"props\":3}");
        let r = tela((3, Some("<p>3</p>".to_string())), "m.js", "C", &SEM_CSS);
        assert_eq!(r.cabecalho("content-type"), Some("text/html; charset=utf-8"));
        assert_eq!(tela_opcional::<i64>(None, "m.js", "C", &SEM_CSS).status(), 404);
        assert_eq!(navegacao_completa().status(), 204);
    }
}
