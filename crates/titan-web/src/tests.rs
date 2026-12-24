use std::collections::HashMap;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use tower::ServiceExt;

use super::*;

/// Os testes que fazem o runtime abortar precisam do modo servidor: sem
/// ele, o `abortar` encerraria o processo de teste inteiro.
fn modo_servidor() {
    titan_runtime::ativar_modo_servidor();
}

async fn corpo(resposta: Response) -> String {
    let bytes = http_body_util::BodyExt::collect(resposta.into_body())
        .await
        .expect("lê o corpo")
        .to_bytes();
    String::from_utf8(bytes.to_vec()).expect("corpo UTF-8")
}

fn pedido(metodo: &str, uri: &str, corpo: &str) -> Request<Body> {
    Request::builder()
        .method(metodo)
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(corpo.to_string()))
        .expect("monta a requisição")
}

#[test]
fn respostas_da_capability() {
    let r = resposta(201, "criado");
    assert_eq!(r.status(), 201);
    assert_eq!(
        r.cabecalho("Content-Type"),
        Some("text/plain; charset=utf-8")
    );
    assert_eq!(r.corpo(), b"criado");

    let r = redireciona("/tarefas");
    assert_eq!(r.status(), 303);
    assert_eq!(r.cabecalho("location"), Some("/tarefas"));
    assert!(r.corpo().is_empty());

    let mut r = html("<p>oi</p>");
    resposta_define_cabecalho(&mut r, "Cache-Control", "no-store");
    resposta_define_cabecalho(&mut r, "cache-control", "max-age=60");
    assert_eq!(r.cabecalho("cache-control"), Some("max-age=60"));
    assert_eq!(resposta_status(&mut r), 200);

    assert_eq!(status(204).corpo(), b"");
    assert_eq!(
        json(200, "[1]").cabecalho("content-type"),
        Some("application/json")
    );
}

#[test]
fn status_fora_da_faixa_e_cabecalho_invalido_abortam_com_mensagem() {
    modo_servidor();
    let erro = protecao::mensagem_do_panico(
        std::panic::catch_unwind(|| resposta(42, "x"))
            .expect_err("status 42 aborta")
            .as_ref(),
    );
    assert_eq!(
        erro,
        "web.resposta: o status 42 não é um status HTTP (100 a 599)."
    );
    let erro = protecao::mensagem_do_panico(
        std::panic::catch_unwind(|| {
            let mut r = status(200);
            resposta_define_cabecalho(&mut r, "x", "a\nb");
        })
        .expect_err("valor com quebra de linha aborta")
        .as_ref(),
    );
    assert!(erro.contains("não cabem num cabeçalho HTTP"), "{erro}");
}

#[test]
fn conversoes_do_retorno_do_controlador() {
    let r = json_de(&vec![1_i64, 2]);
    assert_eq!((r.status(), r.corpo()), (200, &b"[1,2]"[..]));
    let r = opcional::<i64>(&None);
    assert_eq!(r.status(), 404);
    assert_eq!(r.corpo(), "{\"erro\":\"não encontrado\"}".as_bytes());
    assert_eq!(opcional(&Some("a".to_string())).corpo(), b"\"a\"");
    assert_eq!(
        texto_de("oi").cabecalho("content-type"),
        Some("text/plain; charset=utf-8")
    );
    assert_eq!(sem_conteudo().status(), 204);
    assert_eq!(criado(&7_i64).status(), 201);
    let mut erros = HashMap::new();
    erros.insert("titulo".to_string(), "obrigatório".to_string());
    erros.insert("prazo.dia".to_string(), "fora da faixa".to_string());
    let r = invalido(&erros);
    assert_eq!(r.status(), 422);
    assert_eq!(
        String::from_utf8_lossy(r.corpo()),
        "{\"erros\":{\"prazo.dia\":\"fora da faixa\",\"titulo\":\"obrigatório\"}}"
    );
    // T151: o erro falível com campos é 422; sem, 500.
    let r = falha("abc-1", &titan_runtime::Erro::invalido("Gasto", [("nome".to_string(), "já está em uso.".to_string())]));
    assert_eq!(r.status(), 422);
    assert_eq!(String::from_utf8_lossy(r.corpo()), "{\"erros\":{\"nome\":\"já está em uso.\"}}");
    assert_eq!(falha("abc-1", &titan_runtime::Erro::novo("caiu")).status(), 500);
    let r = falhou("abc-1", "índice 9 fora dos limites");
    assert_eq!(r.status(), 500);
    assert_eq!(
        String::from_utf8_lossy(r.corpo()),
        "{\"erro\":\"erro interno\",\"id\":\"abc-1\"}"
    );
}

#[test]
fn query_converte_e_junta_os_erros() {
    let mut erros = HashMap::new();
    assert_eq!(i64::converte(Some("12")), Ok(12));
    assert_eq!(
        i64::converte(Some("doze")),
        Err("esperava integer, veio \"doze\"".to_string())
    );
    assert_eq!(i64::converte(None), Err("obrigatório".to_string()));
    assert_eq!(Option::<i64>::converte(None), Ok(None));
    assert_eq!(Option::<bool>::converte(Some("1")), Ok(Some(true)));
    assert!(f64::converte(Some("inf")).is_err());
    // T146: decimal pelo texto canônico.
    let d = titan_runtime::Decimal::converte(Some("32.90")).unwrap();
    assert_eq!(d.to_string(), "32.90");
    assert_eq!(
        titan_runtime::Decimal::converte(Some("32,90")),
        Err("esperava decimal, veio \"32,90\"".to_string())
    );
    // T147: datas pelo texto.
    assert_eq!(titan_runtime::Data::converte(Some("2026-12-01")).unwrap().to_string(), "2026-12-01");
    assert_eq!(
        titan_runtime::Data::converte(Some("01/12/2026")),
        Err("esperava data, veio \"01/12/2026\"".to_string())
    );
    assert_eq!(
        titan_runtime::DataHora::converte(Some("2026-12-01T10:00:00-03:00")).unwrap().to_string(),
        "2026-12-01T13:00:00.000Z"
    );
    erros.insert("x".to_string(), "y".to_string());
    assert_eq!(erros.len(), 1);
}

#[tokio::test]
async fn protegido_apanha_o_abortar_e_o_panico() {
    modo_servidor();
    let ok = protegido(async { 7 }).await;
    assert_eq!(ok, Ok(7));
    let erro = protegido(async {
        tokio::task::yield_now().await;
        titan_runtime::abortar("divisão por zero");
    })
    .await;
    assert_eq!(erro, Err("divisão por zero".to_string()));
    #[allow(clippy::unnecessary_literal_unwrap)]
    let erro = protegido(async { None::<i64>.expect("sem valor") }).await;
    assert_eq!(erro, Err("pânico: sem valor".to_string()));
}

/// Um handler como o gerado: extrai o [`Pedido`], protege o controlador e
/// converte o retorno.
async fn soma(pedido: Pedido) -> Resposta {
    let mut erros = HashMap::new();
    let a: i64 = pedido.query("a", &mut erros);
    let b: Option<i64> = pedido.query("b", &mut erros);
    if !erros.is_empty() {
        return invalido(&erros);
    }
    let id = pedido.id().to_string();
    let resultado = protegido(async move {
        if a < 0 {
            titan_runtime::abortar("a negativo");
        }
        Ok::<i64, titan_runtime::Erro>(a + b.unwrap_or(0))
    })
    .await;
    responde(&id, resultado, |v| json_de(&v))
}

async fn item(pedido: Pedido) -> Resposta {
    match pedido.caminho_inteiro("id") {
        Ok(id) => json_de(&id),
        Err(r) => r,
    }
}

#[derive(titan_json::serde::Deserialize)]
#[serde(crate = "titan_json::serde")]
struct Nova {
    titulo: String,
}

async fn cria(pedido: Pedido) -> Resposta {
    match pedido.corpo::<Nova>() {
        Ok(n) => {
            let mut r = json(201, &titan_json::codifica(&n.titulo));
            resposta_define_cabecalho(&mut r, "x-content-type-options", "outro");
            r
        }
        Err(r) => r,
    }
}

fn rotas() -> Router {
    app(Router::new()
        .route("/soma", get(soma))
        .route("/itens/{id}", get(item))
        .route("/itens", post(cria)))
}

#[tokio::test]
async fn servidor_responde_com_os_middlewares_padrao() {
    modo_servidor();
    let r = rotas()
        .oneshot(pedido("GET", "/soma?a=1&b=2", ""))
        .await
        .expect("responde");
    assert_eq!(r.status(), StatusCode::OK);
    let id = r.headers()["x-request-id"]
        .to_str()
        .expect("id")
        .to_string();
    assert!(!id.is_empty());
    assert_eq!(r.headers()["x-content-type-options"], "nosniff");
    assert_eq!(r.headers()["x-frame-options"], "DENY");
    assert!(
        r.headers()["content-security-policy"]
            .to_str()
            .expect("csp")
            .contains("default-src 'self'")
    );
    assert!(r.headers().get("access-control-allow-origin").is_none());
    assert_eq!(corpo(r).await, "3");

    // O id do cliente é preservado.
    let mut req = pedido("GET", "/soma?a=2&b=3", "");
    req.headers_mut()
        .insert("x-request-id", "meu-id".parse().expect("valor"));
    let r = rotas().oneshot(req).await.expect("responde");
    assert_eq!(r.headers()["x-request-id"], "meu-id");
    assert_eq!(corpo(r).await, "5");
}

#[tokio::test]
async fn erros_da_requisicao_em_portugues() {
    modo_servidor();
    let r = rotas()
        .oneshot(pedido("GET", "/soma?a=x&b=y", ""))
        .await
        .expect("responde");
    assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        corpo(r).await,
        "{\"erros\":{\"a\":\"esperava integer, veio \\\"x\\\"\",\"b\":\"esperava integer, veio \\\"y\\\"\"}}"
    );
    let r = rotas()
        .oneshot(pedido("GET", "/itens/abc", ""))
        .await
        .expect("responde");
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
    let r = rotas()
        .oneshot(pedido("GET", "/itens/41", ""))
        .await
        .expect("responde");
    assert_eq!(corpo(r).await, "41");
    let r = rotas()
        .oneshot(pedido("GET", "/nada", ""))
        .await
        .expect("responde");
    assert_eq!(r.status(), StatusCode::NOT_FOUND);

    let r = rotas()
        .oneshot(pedido("POST", "/itens", "{\"titulo\": 3}"))
        .await
        .expect("responde");
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    let texto = corpo(r).await;
    assert!(
        texto.contains("json.decodifica") && texto.contains("titulo"),
        "{texto}"
    );
    let r = rotas()
        .oneshot(pedido("POST", "/itens", ""))
        .await
        .expect("responde");
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);

    let r = rotas()
        .oneshot(pedido("POST", "/itens", "{\"titulo\": \"t\"}"))
        .await
        .expect("responde");
    assert_eq!(r.status(), StatusCode::CREATED);
    // O cabeçalho que a rota definiu vence o padrão.
    assert_eq!(r.headers()["x-content-type-options"], "outro");
    assert_eq!(corpo(r).await, "\"t\"");

    let grande = format!("{{\"titulo\": \"{}\"}}", "a".repeat(LIMITE_DO_CORPO));
    let r = rotas()
        .oneshot(pedido("POST", "/itens", &grande))
        .await
        .expect("responde");
    assert_eq!(r.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn erro_de_execucao_vira_500_e_o_servidor_segue() {
    modo_servidor();
    let app = rotas();
    let r = app
        .clone()
        .oneshot(pedido("GET", "/soma?a=-1", ""))
        .await
        .expect("responde");
    assert_eq!(r.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let id = r.headers()["x-request-id"]
        .to_str()
        .expect("id")
        .to_string();
    assert_eq!(
        corpo(r).await,
        format!("{{\"erro\":\"erro interno\",\"id\":\"{id}\"}}")
    );
    let r = app
        .oneshot(pedido("GET", "/soma?a=1", ""))
        .await
        .expect("responde");
    assert_eq!(r.status(), StatusCode::OK);
}

#[tokio::test]
async fn resposta_vazia_nao_ganha_content_type() {
    let app = app(Router::new()
        .route("/vazio", get(|| async { sem_conteudo() }))
        .route("/vai", get(|| async { redireciona("/la") })));
    let r = app
        .clone()
        .oneshot(pedido("GET", "/vazio", ""))
        .await
        .expect("responde");
    assert_eq!(r.status(), StatusCode::NO_CONTENT);
    assert!(r.headers().get("content-type").is_none());
    let r = app
        .oneshot(pedido("GET", "/vai", ""))
        .await
        .expect("responde");
    assert_eq!(r.status(), StatusCode::SEE_OTHER);
    assert_eq!(r.headers()["location"], "/la");
    assert!(r.headers().get("content-type").is_none());
}

#[tokio::test]
async fn compressao_quando_o_cliente_aceita() {
    let grande = "x".repeat(4096);
    let app = app(Router::new().route(
        "/g",
        get(move || {
            let g = grande.clone();
            async move { texto_de(&g) }
        }),
    ));
    let mut req = pedido("GET", "/g", "");
    req.headers_mut()
        .insert("accept-encoding", "gzip".parse().expect("valor"));
    let r = app.oneshot(req).await.expect("responde");
    assert_eq!(r.headers()["content-encoding"], "gzip");
}

#[test]
fn cors_so_quando_configurado() {
    assert!(servidor::cors_de(None).is_none());
    assert!(servidor::cors_de(Some("  ")).is_none());
    assert!(servidor::cors_de(Some("*")).is_some());
    assert!(servidor::cors_de(Some("https://a.com, https://b.com")).is_some());
}

#[derive(Clone, Default)]
struct Contagem {
    n: i64,
    nomes: Vec<String>,
}

async fn incrementa(e: &mut Contagem, nome: &str) -> Result<i64, titan_runtime::Erro> {
    e.n += 1;
    e.nomes.push(nome.to_string());
    tokio::task::yield_now().await;
    match nome {
        "falha" => Err(titan_runtime::Erro::novo("nome proibido".to_string())),
        "aborta" => titan_runtime::abortar("abortou no meio"),
        _ => Ok(e.n),
    }
}

async fn conta(
    axum::extract::State(estado): axum::extract::State<Compartilhado<Contagem>>,
    pedido: Pedido,
) -> Resposta {
    let mut erros = HashMap::new();
    let nome: String = pedido.query("nome", &mut erros);
    let id = pedido.id().to_string();
    let resultado = com_estado(&estado, async |e: &mut Contagem| incrementa(e, &nome).await).await;
    responde(&id, resultado, |v| json_de(&v))
}

#[tokio::test]
async fn estado_volta_ao_de_antes_quando_a_requisicao_falha() {
    modo_servidor();
    let estado = compartilhar(Contagem::default());
    let app = app(Router::new()
        .route("/conta", get(conta))
        .with_state(estado.clone()));
    for (nome, status) in [
        ("a", StatusCode::OK),
        ("falha", StatusCode::INTERNAL_SERVER_ERROR),
        ("aborta", StatusCode::INTERNAL_SERVER_ERROR),
        ("b", StatusCode::OK),
    ] {
        let r = app
            .clone()
            .oneshot(pedido("GET", &format!("/conta?nome={nome}"), ""))
            .await
            .expect("responde");
        assert_eq!(r.status(), status, "{nome}");
    }
    let fim = estado.lock().await;
    assert_eq!(fim.n, 2);
    assert_eq!(fim.nomes, ["a", "b"]);
}

#[tokio::test]
async fn requisicoes_com_estado_concorrentes_nao_se_perdem() {
    modo_servidor();
    let estado = compartilhar(Contagem::default());
    let app = app(Router::new()
        .route("/conta", get(conta))
        .with_state(estado.clone()));
    let mut tarefas = Vec::new();
    for i in 0..50 {
        let app = app.clone();
        tarefas.push(tokio::spawn(async move {
            app.oneshot(pedido("GET", &format!("/conta?nome=n{i}"), ""))
                .await
                .expect("responde")
                .status()
        }));
    }
    for t in tarefas {
        assert_eq!(t.await.expect("tarefa"), StatusCode::OK);
    }
    assert_eq!(estado.lock().await.n, 50);
}

/// A saúde e a prontidão (T193). Um teste só: a conferência do banco e a
/// ordem de parar são do processo.
#[tokio::test]
async fn t193_saude_e_prontidao() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    static NO_AR: AtomicBool = AtomicBool::new(true);
    static IDAS: AtomicUsize = AtomicUsize::new(0);
    let app = rotas();
    let pede = |caminho: &'static str| {
        let app = app.clone();
        async move {
            let r = app.oneshot(pedido("GET", caminho, "")).await.expect("responde");
            let fecha = r.headers().get("connection").is_some_and(|v| v == "close");
            (r.status().as_u16(), fecha, corpo(r).await)
        }
    };
    let ok = |s: u16, fecha: bool, estado: &str| (s, fecha, format!("{{\"status\":\"{estado}\"}}"));
    assert_eq!(pede("/_titan/saude").await, ok(200, false, "ok"));
    assert_eq!(pede("/_titan/pronto").await, ok(200, false, "pronto"), "sem banco, basta atender");

    prontidao::define(|| {
        Box::pin(async {
            IDAS.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            if NO_AR.load(Ordering::SeqCst) { Ok(()) } else { Err("conexão recusada".to_string()) }
        })
    });
    // Muitos pedidos juntos são uma ida ao banco.
    let juntos: Vec<_> = (0..20).map(|_| tokio::spawn(pede("/_titan/pronto"))).collect();
    for j in juntos {
        assert_eq!(j.await.expect("tarefa"), ok(200, false, "pronto"));
    }
    assert_eq!(IDAS.load(Ordering::SeqCst), 1);
    NO_AR.store(false, Ordering::SeqCst);
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    // O motivo fica no log, e não na resposta.
    assert_eq!(pede("/_titan/pronto").await, ok(503, false, "sem banco"));
    assert_eq!(pede("/_titan/saude").await, ok(200, false, "ok"), "o processo segue de pé");
    NO_AR.store(true, Ordering::SeqCst);
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    assert_eq!(pede("/_titan/pronto").await, ok(200, false, "pronto"));

    prontidao::vai_parar();
    assert_eq!(pede("/_titan/pronto").await, ok(503, true, "parando"));
    assert_eq!(pede("/_titan/saude").await, ok(200, true, "ok"));
    assert_eq!(pede("/itens/7").await, (200, true, "7".to_string()), "ainda atende");
}

#[test]
fn t193_o_valor_de_titan_docs() {
    let ligada = crate::servidor::documentacao_ligada;
    assert_eq!((ligada(None), ligada(Some("")), ligada(Some("1"))), (Ok(true), Ok(true), Ok(true)));
    assert_eq!(ligada(Some(" 0 ")), Ok(false));
    assert!(ligada(Some("nao")).expect_err("errado").contains("'nao'"));
}

#[tokio::test]
async fn documentacao_servida_daqui_e_dentro_da_csp() {
    let app = app_com_documentacao(Router::new(), "{\"openapi\":\"3.1.0\"}");
    let r = app
        .clone()
        .oneshot(pedido("GET", "/openapi.json", ""))
        .await
        .expect("responde");
    assert_eq!(r.headers()["content-type"], "application/json");
    assert_eq!(corpo(r).await, "{\"openapi\":\"3.1.0\"}");
    let r = app
        .clone()
        .oneshot(pedido("GET", "/docs", ""))
        .await
        .expect("responde");
    assert!(
        r.headers()["content-security-policy"]
            .to_str()
            .expect("csp")
            .starts_with("default-src 'self'")
    );
    let html = corpo(r).await;
    // Nada inline: o script e o estilo vêm por URL da mesma origem.
    assert!(
        html.contains("<script type=\"module\" src=\"/docs/app.js\"></script>"),
        "{html}"
    );
    assert!(
        !html.contains("<style") && !html.contains(" style=") && !html.contains("onclick"),
        "{html}"
    );
    for (caminho, tipo) in [
        ("/docs/app.js", "text/javascript; charset=utf-8"),
        ("/docs/estilo.css", "text/css; charset=utf-8"),
    ] {
        let r = app
            .clone()
            .oneshot(pedido("GET", caminho, ""))
            .await
            .expect("responde");
        assert_eq!(r.status(), StatusCode::OK, "{caminho}");
        assert_eq!(r.headers()["content-type"], tipo);
    }
}

/// T142: o cliente servido pelo nome com hash (imutável) e pelo nome
/// simples (ETag, `304`), o `publico/`, a CSP da página com importmap e o
/// `<head>` da tela.
static CLIENTE: Cliente = Cliente {
    arquivos: &[
        ("titan/tela.js", "titan/tela.abc123.js", "export const x = 1;"),
        ("estilo.css", "estilo.def456.css", ".a.t-x{color:red}"),
    ],
    cabeca: "<link rel=\"stylesheet\" href=\"/_titan/estilo.def456.css\"><script type=\"importmap\">{}</script>",
    script_inline: "'sha256-AAAA'",
    telas: &[("ui.js", "<script type=\"module\" src=\"/_titan/titan/tela.abc123.js\"></script>")],
    publico: &[("img/logo.svg", "e1", b"<svg/>"), ("dados.bin", "e2", &[0, 1, 2])],
    formulario: "",
};

#[tokio::test]
async fn cliente_com_hash_etag_publico_e_csp() {
    let app = || app(com_cliente(Router::new(), &CLIENTE));
    let pede = |uri: &str, etag: Option<&str>| {
        let mut b = Request::builder().uri(uri);
        if let Some(e) = etag {
            b = b.header("if-none-match", e);
        }
        b.body(Body::empty()).expect("monta")
    };

    let r = app().oneshot(pede("/_titan/titan/tela.abc123.js", None)).await.expect("responde");
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(r.headers()["cache-control"], "public, max-age=31536000, immutable");
    assert_eq!(r.headers()["content-type"], "text/javascript; charset=utf-8");
    assert_eq!(corpo(r).await, "export const x = 1;");

    let r = app().oneshot(pede("/_titan/estilo.css", None)).await.expect("responde");
    assert_eq!((r.status(), r.headers()["cache-control"].to_str().unwrap()), (StatusCode::OK, "no-cache"));
    assert_eq!(r.headers()["etag"], "\"estilo.def456.css\"");
    assert_eq!(r.headers()["content-type"], "text/css; charset=utf-8");
    let r = app().oneshot(pede("/_titan/estilo.css", Some("\"velho\", \"estilo.def456.css\""))).await.expect("responde");
    assert_eq!(r.status(), StatusCode::NOT_MODIFIED);
    assert_eq!(corpo(r).await, "");

    let r = app().oneshot(pede("/publico/img/logo.svg", None)).await.expect("responde");
    assert_eq!((r.status(), r.headers()["content-type"].to_str().unwrap()), (StatusCode::OK, "image/svg+xml"));
    assert_eq!(r.headers()["etag"], "\"e1\"");
    assert_eq!(corpo(r).await, "<svg/>");
    let r = app().oneshot(pede("/publico/dados.bin", Some("\"e2\""))).await.expect("responde");
    assert_eq!(r.status(), StatusCode::NOT_MODIFIED);
    for fora in ["/publico/../Cargo.toml", "/publico/img", "/_titan/titan/tela.velho.js", "/_titan/x.js"] {
        let r = app().oneshot(pede(fora, None)).await.expect("responde");
        assert_eq!(r.status(), StatusCode::NOT_FOUND, "{fora}");
    }

    // A página com importmap leva a CSP com o hash; o fragmento, a padrão.
    let pagina = pagina("<!doctype html><html><head></head><body>c</body></html>", &CLIENTE);
    assert_eq!(
        pagina.cabecalho("content-security-policy"),
        Some("default-src 'self'; script-src 'self' 'sha256-AAAA'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'")
    );
    assert_eq!(super::pagina("<p>c</p>", &CLIENTE).cabecalho("content-security-policy"), None);
    let tela = tela((1, Some("<!doctype html><html><head></head><body>c</body></html>".to_string())), "ui.js", "C", &CLIENTE);
    assert!(tela.cabecalho("content-security-policy").is_some_and(|c| c.contains("'sha256-AAAA'")));
    let html = String::from_utf8(tela.corpo().to_vec()).expect("utf-8");
    assert!(
        html.contains(
            "<head><link rel=\"stylesheet\" href=\"/_titan/estilo.def456.css\"><script type=\"importmap\">{}</script>\
             <script type=\"application/json\" id=\"titan-tela\">{\"modulo\":\"ui.js\",\"componente\":\"C\",\"props\":1}</script>\
             <script type=\"module\" src=\"/_titan/titan/tela.abc123.js\"></script></head>"
        ),
        "{html}"
    );
    assert_eq!(tipo_do_arquivo("a/B.WOFF2"), "font/woff2");
    assert_eq!(tipo_do_arquivo("sem-extensao"), "application/octet-stream");
}

fn formulario(metodo: &str, uri: &str, corpo: &str) -> Request<Body> {
    Request::builder()
        .method(metodo)
        .uri(uri)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from(corpo.to_string()))
        .expect("monta a requisição")
}

#[tokio::test]
async fn campos_do_formulario_com_os_costumes_do_html() {
    use axum::extract::FromRequest;
    let p = Pedido::from_request(
        formulario("POST", "/x", "n=5&n=7&vazio=&texto=&caixa=on&lista=a&lista=&lista=b&nums=1&nums=x"),
        &(),
    )
    .await
    .unwrap_or_else(|_| panic!("lê o formulário"));
    assert!(p.e_formulario());
    let mut erros = HashMap::new();
    // O último valor vale; o vazio é "não veio", menos no `string`.
    assert_eq!(p.formulario::<i64>("n", &mut erros), Some(7));
    assert_eq!(p.formulario::<Option<i64>>("vazio", &mut erros), Some(None));
    assert_eq!(p.formulario::<String>("texto", &mut erros), Some(String::new()));
    assert_eq!(p.formulario::<Option<String>>("texto", &mut erros), Some(None));
    // A caixa: marcada é `true`, ausente é `false`, mesmo com padrão.
    assert_eq!(p.formulario::<bool>("caixa", &mut erros), Some(true));
    assert_eq!(p.formulario::<bool>("outra", &mut erros), Some(false));
    assert_eq!(p.formulario_padrao::<bool>("outra", &mut erros, || true), Some(false));
    // A lista pula os vazios; o padrão vale para o resto do que não veio.
    assert_eq!(p.formulario::<Vec<String>>("lista", &mut erros), Some(vec!["a".to_string(), "b".to_string()]));
    assert_eq!(p.formulario_padrao::<i64>("vazio", &mut erros, || 3), Some(3));
    assert!(erros.is_empty(), "{erros:?}");
    assert_eq!(p.formulario::<i64>("sumido", &mut erros), None);
    assert_eq!(p.formulario::<Vec<i64>>("nums", &mut erros), None);
    assert_eq!(erros["sumido"], "obrigatório");
    assert_eq!(erros["nums"], "item 2: esperava integer, veio \"x\"");
    // Um formulário numa rota que só recebe JSON é 415.
    let erro = p.corpo::<HashMap<String, String>>().expect_err("415");
    assert_eq!(erro.status(), 415);
}

/// O número digitado em português: a vírgula separa as casas, e o ponto antes
/// dela, os milhares. Só no formulário: a query e o JSON seguem com o ponto.
#[tokio::test]
async fn o_decimal_com_virgula_num_formulario() {
    use axum::extract::FromRequest;
    use titan_runtime::Decimal;
    let le = |texto: &'static str| async move {
        let corpo = format!("v={texto}");
        let p = Pedido::from_request(formulario("POST", "/x", &corpo), &()).await.unwrap_or_else(|_| panic!("lê"));
        let mut erros = HashMap::new();
        let lido = p.formulario::<Decimal>("v", &mut erros);
        assert_eq!(p.formulario::<f64>("v", &mut HashMap::new()).is_some(), lido.is_some(), "{texto}");
        lido.map(|d| d.to_string()).ok_or_else(|| erros.remove("v").expect("o erro"))
    };
    for (digitado, valor) in [
        ("149,90", "149.90"),
        ("1.149,90", "1149.90"),
        ("12.345.678,9", "12345678.9"),
        ("-3,5", "-3.5"),
        ("0,05", "0.05"),
        ("1500,00", "1500.00"),
        // Sem vírgula nada muda: é assim que o campo traz o que está gravado.
        ("149.90", "149.90"),
        ("1.500", "1.500"),
        ("7", "7"),
    ] {
        assert_eq!(le(digitado).await, Ok(valor.to_string()), "{digitado}");
    }
    for errado in ["1,2,3", "1.23,4", "1234.567,8", "1,234.50", ",5", "5,", "a,5", "1..234,5"] {
        assert_eq!(le(errado).await, Err(format!("esperava decimal, veio \"{errado}\"")), "{errado}");
    }
}

#[tokio::test]
async fn o_metodo_do_formulario_vem_antes_do_roteamento() {
    async fn qual(pedido: Pedido) -> Resposta {
        texto(&format!("{} {}", pedido.requisicao().metodo, pedido.sobreposto()))
    }
    let app = || {
        app(Router::new().route("/r", post(qual).put(qual).delete(qual).patch(qual)))
    };
    for (corpo, esperado) in [
        ("_metodo=PUT", "PUT true"),
        ("_metodo=delete&x=1", "DELETE true"),
        ("_metodo=Patch", "PATCH true"),
        ("_metodo=GET", "POST false"),
        ("x=1", "POST false"),
    ] {
        let r = app().oneshot(formulario("POST", "/r", corpo)).await.expect("responde");
        assert_eq!(corpo_de(r).await, esperado, "{corpo}");
    }
    // Só no POST de formulário: um JSON com `_metodo` continua POST.
    let r = app().oneshot(pedido("POST", "/r", "{\"_metodo\":\"PUT\"}")).await.expect("responde");
    assert_eq!(corpo_de(r).await, "POST false");
}

async fn corpo_de(r: Response) -> String {
    corpo(r).await
}

#[tokio::test]
async fn alteracao_de_outro_site_e_403_e_o_hsts_fora_do_loopback() {
    async fn ok() -> Resposta {
        texto("ok")
    }
    let app = || app(Router::new().route("/r", post(ok).get(ok)));
    let req = |metodo: &str, cabecalhos: &[(&str, &str)]| {
        let mut b = Request::builder().method(metodo).uri("/r");
        for (n, v) in cabecalhos {
            b = b.header(*n, *v);
        }
        b.body(Body::empty()).expect("req")
    };
    let status = |r: Response| r.status().as_u16();
    // A mesma origem, sem `Origin` e o GET de qualquer lugar passam.
    for (metodo, cab) in [
        ("POST", vec![("host", "loja.exemplo"), ("origin", "https://loja.exemplo")]),
        ("POST", vec![("host", "loja.exemplo:443"), ("origin", "https://loja.exemplo")]),
        ("POST", vec![("host", "127.0.0.1:8000"), ("origin", "http://127.0.0.1:8000")]),
        ("POST", vec![("host", "loja.exemplo")]),
        ("POST", vec![("host", "loja.exemplo"), ("sec-fetch-site", "same-origin")]),
        ("GET", vec![("host", "loja.exemplo"), ("origin", "https://mal.exemplo"), ("sec-fetch-site", "cross-site")]),
    ] {
        let r = app().oneshot(req(metodo, &cab)).await.expect("responde");
        assert_eq!(status(r), 200, "{metodo} {cab:?}");
    }
    // Outro site, `null` ou `cross-site`: 403, antes da rota.
    for cab in [
        vec![("host", "loja.exemplo"), ("origin", "https://mal.exemplo")],
        vec![("host", "loja.exemplo"), ("origin", "http://loja.exemplo.mal.exemplo")],
        vec![("host", "loja.exemplo"), ("origin", "null")],
        vec![("host", "loja.exemplo"), ("sec-fetch-site", "cross-site")],
    ] {
        let r = app().oneshot(req("POST", &cab)).await.expect("responde");
        assert_eq!(status(r), 403, "{cab:?}");
    }
    // HSTS e `Permissions-Policy`: o primeiro só fora do loopback.
    let r = app().oneshot(req("GET", &[("host", "loja.exemplo")])).await.expect("responde");
    assert_eq!(r.headers()["strict-transport-security"], "max-age=31536000; includeSubDomains");
    assert!(r.headers()["permissions-policy"].to_str().expect("ascii").contains("camera=()"));
    let r = app().oneshot(req("GET", &[("host", "localhost:8000")])).await.expect("responde");
    assert!(!r.headers().contains_key("strict-transport-security"));
}

#[test]
fn volta_do_formulario_so_para_este_site() {
    for ok in ["/", "/gastos/novo?x=1", "/a%20b", "/p/1#topo"] {
        assert_eq!(crate::caminho_local(ok).as_deref(), Some(ok), "{ok}");
    }
    for ruim in ["", "gastos", "//mal.exemplo", "/\\mal.exemplo", "https://mal.exemplo/", "/a b", "/a\nb", "/ã", "javascript:alert(1)"] {
        assert_eq!(crate::caminho_local(ruim), None, "{ruim:?}");
    }
    let r = crate::caminho_do_referer;
    assert_eq!(r("https://loja.exemplo/gastos/novo?x=1#f", "loja.exemplo").as_deref(), Some("/gastos/novo?x=1"));
    assert_eq!(r("http://127.0.0.1:8000/novo", "127.0.0.1:8000").as_deref(), Some("/novo"));
    assert_eq!(r("https://loja.exemplo", "loja.exemplo:443").as_deref(), Some("/"));
    assert_eq!(r("https://mal.exemplo/novo", "loja.exemplo"), None);
    assert_eq!(r("https://loja.exemplo.mal.exemplo/novo", "loja.exemplo"), None);
    assert_eq!(r("lixo", "loja.exemplo"), None);
}

#[tokio::test]
async fn envio_pelo_runtime_recebe_o_destino_e_nao_o_redirecionamento() {
    async fn vai() -> Resposta {
        crate::redireciona("/feito?x=1")
    }
    let app = || app(Router::new().route("/r", post(vai)));
    let req = |runtime: bool| {
        let mut b = Request::builder().method("POST").uri("/r").header("host", "localhost");
        if runtime {
            b = b.header("x-titan-form", "1");
        }
        b.body(Body::empty()).expect("req")
    };
    let r = app().oneshot(req(false)).await.expect("responde");
    assert_eq!(r.status().as_u16(), 303);
    assert_eq!(r.headers()["location"], "/feito?x=1");
    let r = app().oneshot(req(true)).await.expect("responde");
    assert_eq!(r.status().as_u16(), 204);
    assert_eq!(r.headers()["x-titan-destino"], "/feito?x=1");
    assert!(!r.headers().contains_key("location"));
}

/// T164: o `formulario.js` vai só na página com `<form data-titan-form>`.
#[test]
fn o_script_do_formulario_so_na_pagina_com_formulario() {
    static COM_FORM: Cliente = Cliente {
        cabeca: "<script type=\"importmap\">{}</script>",
        formulario: "<script type=\"module\" src=\"/_titan/titan/formulario.f0.js\"></script>",
        ..Cliente::VAZIO
    };
    let corpo = |html: &str| {
        let r = crate::tela::pagina(html, &COM_FORM);
        String::from_utf8(r.corpo.clone()).expect("utf-8")
    };
    let sem = corpo("<!doctype html><html><head></head><body><form method=\"get\"></form></body></html>");
    assert!(sem.contains("importmap") && !sem.contains("formulario.f0.js"), "{sem}");
    let com = corpo("<html><head></head><body><form action=\"/a\" method=\"post\" data-titan-form=\"m:R\"></form></body></html>");
    assert!(com.contains("</script><script type=\"module\" src=\"/_titan/titan/formulario.f0.js\"></script></head>"), "{com}");
}

// ---- T166: páginas de erro em HTML ----------------------------------------

/// Um pedido de navegador: `Accept: text/html`.
fn do_navegador(metodo: &str, uri: &str, corpo: &str) -> Request<Body> {
    Request::builder()
        .method(metodo)
        .uri(uri)
        .header("host", "loja.exemplo")
        .header("accept", "text/html,application/xhtml+xml,*/*;q=0.8")
        .header("content-type", "application/x-www-form-urlencoded")
        .header("content-length", corpo.len())
        .body(Body::from(corpo.to_string()))
        .expect("monta a requisição")
}

async fn falha_feia(_: Pedido) -> Resposta {
    let resultado = protegido(async move {
        titan_runtime::abortar("segredo do servidor: senha=123");
        #[allow(unreachable_code)]
        Ok::<i64, titan_runtime::Erro>(0)
    })
    .await;
    responde("x", resultado, |v| json_de(&v))
}

fn rotas_com_erros(erros: PaginasDeErro) -> Router {
    async fn escolhida() -> Resposta {
        json(404, "{\"erro\":\"do programa\"}")
    }
    async fn so_status() -> Resposta {
        status(404)
    }
    async fn invalida() -> Resposta {
        let mut e = HashMap::new();
        e.insert("nome".to_string(), "é obrigatório <b>".to_string());
        invalido(&e)
    }
    async fn com_cookie() -> Resposta {
        let mut r = nao_encontrado();
        resposta_define_cabecalho(&mut r, "set-cookie", "a=1; Path=/");
        r
    }
    app_com_erros(
        Router::new()
            .route("/soma", get(soma))
            .route("/falha", get(falha_feia))
            .route("/escolhida", get(escolhida))
            .route("/so-status", get(so_status))
            .route("/invalida", post(invalida))
            .route("/cookie", get(com_cookie))
            .route("/api/itens/{id}", get(item))
            .route("/api/falha", get(falha_feia)),
        erros,
    )
}

const SO_API: PaginasDeErro = PaginasDeErro {
    api: &["/api/itens/{id}", "/api/falha"],
    prefixos_api: &["/api"],
    ..PaginasDeErro::PADRAO
};

/// A página padrão: HTML simples, sem nada inline, sob a CSP padrão.
#[track_caller]
fn confere_pagina(r: &Response, status: u16) {
    assert_eq!(r.status().as_u16(), status);
    assert_eq!(r.headers()["content-type"], "text/html; charset=utf-8");
    let csp = r.headers()["content-security-policy"].to_str().expect("csp");
    assert!(csp.contains("default-src 'self'"), "{csp}");
}

#[tokio::test]
async fn erro_vira_pagina_para_quem_pede_html() {
    modo_servidor();
    let app = || rotas_com_erros(SO_API);

    // O caminho que não existe.
    let r = app().oneshot(do_navegador("GET", "/nao-existe", "")).await.expect("responde");
    confere_pagina(&r, 404);
    let html = corpo(r).await;
    assert!(html.starts_with("<!doctype html>") && html.contains("<title>Página não encontrada</title>"), "{html}");
    assert!(!html.contains("<style") && !html.contains("<script") && !html.contains(" style="), "{html}");
    // Sem `Accept: text/html`, o JSON (T167: com corpo e `Content-Type`),
    // que não é da API e não vem como anexo.
    let r = app().oneshot(pedido("GET", "/nao-existe", "")).await.expect("responde");
    assert_eq!(r.status().as_u16(), 404);
    assert_eq!(r.headers()["content-type"], "application/json");
    assert!(!r.headers().contains_key("content-disposition"));
    assert_eq!(corpo(r).await, "{\"erro\":\"não encontrado\"}");

    // O 500 mostra o id, e nada do erro.
    let r = app().oneshot(do_navegador("GET", "/falha", "")).await.expect("responde");
    confere_pagina(&r, 500);
    let id = r.headers()["x-request-id"].to_str().expect("id").to_string();
    let html = corpo(r).await;
    assert!(html.contains(&format!("<code>{id}</code>")) && html.contains("<h1>Erro interno</h1>"), "{html}");
    assert!(!html.contains("segredo") && !html.contains("senha"), "{html}");

    // O 422 da query, com os campos escapados.
    let r = app().oneshot(do_navegador("GET", "/soma?a=x", "")).await.expect("responde");
    confere_pagina(&r, 422);
    let html = corpo(r).await;
    assert!(html.contains("<li><strong>a</strong>:"), "{html}");
    let r = app().oneshot(do_navegador("POST", "/invalida", "")).await.expect("responde");
    confere_pagina(&r, 422);
    let html = corpo(r).await;
    assert!(html.contains("é obrigatório &lt;b&gt;") && !html.contains("<b>"), "{html}");

    // O 405, com o `Allow` mantido.
    let r = app().oneshot(do_navegador("POST", "/soma", "")).await.expect("responde");
    confere_pagina(&r, 405);
    assert!(r.headers().contains_key("allow"));

    // O 413 do limite do corpo, que responde antes do handler.
    let grande = "a".repeat(LIMITE_DO_CORPO + 1);
    let r = app().oneshot(do_navegador("POST", "/invalida", &grande)).await.expect("responde");
    confere_pagina(&r, 413);
    assert!(corpo(r).await.contains("<h1>Envio grande demais</h1>"));

    // O 403 da origem, com a mensagem do framework.
    let mut req = do_navegador("POST", "/invalida", "");
    req.headers_mut().insert("origin", "https://mal.exemplo".parse().expect("origin"));
    let r = app().oneshot(req).await.expect("responde");
    confere_pagina(&r, 403);
    assert!(corpo(r).await.contains("<p>Esta alteração veio de outro site"));

    // Os cabeçalhos da resposta original ficam.
    let r = app().oneshot(do_navegador("GET", "/cookie", "")).await.expect("responde");
    confere_pagina(&r, 404);
    assert_eq!(r.headers()["set-cookie"], "a=1; Path=/");

    // `web.status(404)`, sem corpo, ganha a página; o corpo que o programa
    // escolheu fica.
    let r = app().oneshot(do_navegador("GET", "/so-status", "")).await.expect("responde");
    confere_pagina(&r, 404);
    let r = app().oneshot(do_navegador("GET", "/escolhida", "")).await.expect("responde");
    assert_eq!(r.status().as_u16(), 404);
    assert_eq!(corpo(r).await, "{\"erro\":\"do programa\"}");
}

#[tokio::test]
async fn api_e_envio_do_runtime_continuam_em_json() {
    modo_servidor();
    let app = || rotas_com_erros(SO_API);
    let r = app().oneshot(do_navegador("GET", "/api/itens/abc", "")).await.expect("responde");
    assert_eq!(r.status().as_u16(), 404);
    assert_eq!(r.headers()["content-type"], "application/json");
    // T167: o JSON da API vem como anexo.
    assert_eq!(r.headers()["content-disposition"], "attachment; filename=\"api.json\"");
    let r = app().oneshot(do_navegador("GET", "/api/falha", "")).await.expect("responde");
    assert_eq!(r.status().as_u16(), 500);
    assert!(corpo(r).await.starts_with("{\"erro\":\"erro interno\",\"id\":"));
    // O caminho que não existe debaixo do prefixo da API; o que só começa
    // com as mesmas letras é da web.
    for (uri, html) in [("/api", false), ("/api/nada", false), ("/apitudo", true)] {
        let r = app().oneshot(do_navegador("GET", uri, "")).await.expect("responde");
        assert_eq!(r.status().as_u16(), 404);
        let tipo = r.headers().get("content-type").and_then(|v| v.to_str().ok());
        assert_eq!(tipo == Some("text/html; charset=utf-8"), html, "{uri}");
    }
    // O `formulario.js` mostra o erro no próprio formulário.
    for uri in ["/invalida", "/soma"] {
        let mut req = do_navegador("POST", uri, "");
        req.headers_mut().insert("x-titan-form", "1".parse().expect("valor"));
        let r = app().oneshot(req).await.expect("responde");
        assert!(r.status().is_client_error());
        assert_ne!(r.headers().get("content-type").map(|v| v.to_str().ok()), Some(Some("text/html; charset=utf-8")));
    }
}

#[tokio::test]
async fn erro_com_a_pagina_do_programa() {
    modo_servidor();
    static CLIENTE_DO_ERRO: Cliente = Cliente { cabeca: "<link rel=\"stylesheet\" href=\"/_titan/estilo.e1.css\">", ..Cliente::VAZIO };
    fn pagina(status: u16, mensagem: &str, id: &str) -> Result<String, String> {
        match status {
            // A função do programa falhou: vale a padrão.
            403 => Err("sem página".to_string()),
            405 => titan_runtime::abortar("divisão por zero"),
            404 => Ok(format!("<main class=\"t-x\"><h1>Sumiu</h1><p>{mensagem}</p></main>")),
            _ => Ok(format!(
                "<!doctype html><html><head><title>Ops</title></head><body><p>{status} {id}</p></body></html>"
            )),
        }
    }
    let app = || {
        rotas_com_erros(PaginasDeErro {
            pagina: Some(pagina),
            cliente: &CLIENTE_DO_ERRO,
            ..SO_API
        })
    };
    let r = app().oneshot(do_navegador("GET", "/nao-existe", "")).await.expect("responde");
    assert_eq!(r.status().as_u16(), 404);
    let html = corpo(r).await;
    assert!(html.contains("<title>Página não encontrada</title>") && html.contains("estilo.e1.css"), "{html}");
    assert!(html.contains("<h1>Sumiu</h1><p>Não encontrado.</p>"), "{html}");
    let r = app().oneshot(do_navegador("GET", "/falha", "")).await.expect("responde");
    assert_eq!(r.status().as_u16(), 500);
    let id = r.headers()["x-request-id"].to_str().expect("id").to_string();
    let html = corpo(r).await;
    assert!(html.contains(&format!("<p>500 {id}</p>")) && html.contains("estilo.e1.css"), "{html}");
    let mut req = do_navegador("POST", "/invalida", "");
    req.headers_mut().insert("origin", "https://mal.exemplo".parse().expect("origin"));
    let r = app().oneshot(req).await.expect("responde");
    assert_eq!(r.status().as_u16(), 403);
    assert!(corpo(r).await.contains("<h1>Acesso negado</h1>"));
    let r = app().oneshot(do_navegador("POST", "/soma", "")).await.expect("responde");
    assert_eq!(r.status().as_u16(), 405);
    assert!(corpo(r).await.contains("<h1>Método não permitido</h1>"));
}

#[test]
fn requisicao_com_ip_e_bearer() {
    // T170: o endereço vem da conexão (o `ConnectInfo` do servidor), e o
    // `X-Forwarded-For` sem `TITAN_PROXIES` não conta.
    let (mut partes, ()) = Request::builder()
        .uri("/x")
        .header("x-forwarded-for", "6.6.6.6")
        .header("authorization", "Bearer abc.DEF-1")
        .body(())
        .expect("pedido")
        .into_parts();
    partes
        .extensions
        .insert(axum::extract::ConnectInfo("203.0.113.9:5555".parse::<std::net::SocketAddr>().expect("endereço")));
    let mut r = Requisicao::de_partes(&partes);
    assert_eq!(req_ip(&mut r), "203.0.113.9");
    assert_eq!(req_bearer(&mut r).as_deref(), Some("abc.DEF-1"));
    // Sem conexão (o app chamado direto), vazio.
    let (partes, ()) = Request::builder().uri("/x").body(()).expect("pedido").into_parts();
    let mut r = Requisicao::de_partes(&partes);
    assert_eq!(req_ip(&mut r), "");
    assert_eq!(req_bearer(&mut r), None);
    // Outros esquemas, ou o token vazio, não são bearer.
    for valor in ["Basic YWJj", "Bearer", "Bearer ", "bearer  x y", "Token abc"] {
        let (partes, ()) = Request::builder()
            .uri("/x")
            .header("authorization", valor)
            .body(())
            .expect("pedido")
            .into_parts();
        let mut r = Requisicao::de_partes(&partes);
        assert_eq!(req_bearer(&mut r), None, "{valor}");
    }
    // O esquema não diferencia maiúsculas.
    let (partes, ()) = Request::builder()
        .uri("/x")
        .header("authorization", "bEaReR tok")
        .body(())
        .expect("pedido")
        .into_parts();
    assert_eq!(req_bearer(&mut Requisicao::de_partes(&partes)).as_deref(), Some("tok"));
}

#[tokio::test]
async fn sem_usuario_na_web_sem_rota_de_entrar_e_na_api() {
    // T172: sem rota de entrar, a web responde 401, que vira a página para
    // o navegador; a api, 401 em JSON com `WWW-Authenticate`.
    async fn web_sem_entrar(pedido: Pedido) -> Resposta {
        pedido.sem_usuario(true, None)
    }
    async fn web_com_entrar(pedido: Pedido) -> Resposta {
        pedido.sem_usuario(true, Some("/contas/entrar"))
    }
    async fn api(pedido: Pedido) -> Resposta {
        pedido.sem_usuario(false, Some("/contas/entrar"))
    }
    let app = || {
        app_com_erros(
            Router::new()
                .route("/w", get(web_sem_entrar))
                .route("/e", get(web_com_entrar).post(web_com_entrar))
                .route("/api/a", get(api)),
            PaginasDeErro { api: &["/api/a"], prefixos_api: &["/api"], ..PaginasDeErro::PADRAO },
        )
    };
    let r = app().oneshot(do_navegador("GET", "/w", "")).await.expect("responde");
    assert_eq!(r.status().as_u16(), 401);
    assert!(corpo(r).await.contains("<h1>Entrada necessária</h1>"));
    let r = app().oneshot(do_navegador("GET", "/e?a=1&b=x%20y", "")).await.expect("responde");
    assert_eq!(r.status().as_u16(), 303);
    assert_eq!(
        r.headers().get("location").and_then(|v| v.to_str().ok()),
        Some("/contas/entrar?volta=%2Fe%3Fa%3D1%26b%3Dx%2By")
    );
    let r = app().oneshot(pedido("GET", "/api/a", "")).await.expect("responde");
    assert_eq!(r.status().as_u16(), 401);
    assert_eq!(r.headers().get("www-authenticate").and_then(|v| v.to_str().ok()), Some("Bearer"));
    assert_eq!(corpo(r).await, r#"{"erro":"é preciso entrar para ver isto."}"#);
}

#[test]
fn caminho_local_ou_o_inicio() {
    // T173: o `volta` que veio de fora só serve se for deste site.
    for (veio, vai) in [
        ("/painel?aba=1", "/painel?aba=1"),
        ("/", "/"),
        ("", "/"),
        ("https://mal.exemplo/x", "/"),
        ("//mal.exemplo/x", "/"),
        ("/\\mal.exemplo", "/"),
        ("javascript:alert(1)", "/"),
        ("/a b", "/"),
        ("/a\r\nSet-Cookie: x=1", "/"),
    ] {
        assert_eq!(caminho_local_ou_inicio(veio), vai, "{veio:?}");
    }
}

// ---- T175: o envio de arquivos -----------------------------------------------

#[test]
fn o_tipo_vem_dos_bytes() {
    use crate::arquivo::tipo_pelos_bytes as t;
    assert_eq!(t(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"), "image/png");
    assert_eq!(t(b"\xFF\xD8\xFF\xE0\0\x10JFIF"), "image/jpeg");
    assert_eq!(t(b"GIF89a\x01\0"), "image/gif");
    assert_eq!(t(b"RIFF\0\0\0\0WEBPVP8 "), "image/webp");
    assert_eq!(t(b"%PDF-1.7\n"), "application/pdf");
    assert_eq!(t(b"PK\x03\x04\x14\0"), "application/zip");
    assert_eq!(t(b"\x1F\x8B\x08\0"), "application/gzip");
    assert_eq!(t(b"\0\0\0\x20ftypavif"), "image/avif");
    assert_eq!(t(b"\0\0\0\x18ftypheic"), "image/heic");
    assert_eq!(t(b"\0\0\0\x18ftypisom"), "video/mp4");
    assert_eq!(t(b"ID3\x04\0"), "audio/mpeg");
    assert_eq!(t("data;valor\nmercado;32,90\n".as_bytes()), "text/plain");
    // HTML e SVG são texto: nunca saem com o tipo que o navegador executa.
    assert_eq!(t(b"<!doctype html><script>alert(1)</script>"), "text/plain");
    assert_eq!(t(b"<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"x()\"/>"), "text/plain");
    // O corte no meio de um caractere ainda é texto; um `\0`, não.
    assert_eq!(t(&"ação".as_bytes()[..2]), "text/plain");
    assert_eq!(t(b"abc\0def"), "application/octet-stream");
    assert_eq!(t(&[0xC3, 0x28, 0x41]), "application/octet-stream");
    assert_eq!(t(b""), "text/plain");
}

#[test]
fn tamanho_legivel_e_as_regras_do_arquivo() {
    use crate::arquivo::{tamanho_legivel, tamanho_maximo, tipos};
    assert_eq!(tamanho_legivel(20 * 1024 * 1024), "20 MB");
    assert_eq!(tamanho_legivel(512 * 1024), "512 KB");
    assert_eq!(tamanho_legivel(2 * 1024 * 1024 * 1024), "2 GB");
    assert_eq!(tamanho_legivel(1500), "1500 bytes");

    let png = Arquivo::de_bytes("../../etc/a\u{7}.png", b"\x89PNG\r\n\x1a\nresto").expect("temporário");
    assert_eq!((png.nome(), png.tipo(), png.tamanho()), ("a.png", "image/png", 13));
    let pdf = Arquivo::de_bytes("C:\\Users\\x\\recibo.pdf", b"%PDF-1.4 ...").expect("temporário");
    assert_eq!(pdf.nome(), "recibo.pdf");
    let mut erros = HashMap::new();
    tamanho_maximo(&mut erros, "foto", std::slice::from_ref(&png), 13, "13 bytes");
    tipos(&mut erros, "foto", std::slice::from_ref(&png), &["image/png", "image/jpeg"]);
    assert!(erros.is_empty(), "{erros:?}");
    tamanho_maximo(&mut erros, "foto", &[png.clone(), pdf.clone()], 12, "12 bytes");
    tipos(&mut erros, "anexos", &[png.clone(), pdf.clone()], &["image/png", "image/jpeg", "image/webp"]);
    assert_eq!(erros["foto"], "deve ter até 12 bytes");
    assert_eq!(erros["anexos"], "deve ser PNG, JPEG ou WebP");

    // No JSON, o que se mostra; de JSON, nada.
    assert_eq!(
        titan_json::codifica(&png),
        r#"{"nome":"a.png","tamanho":13,"tipo":"image/png"}"#
    );
    let lido: Result<Arquivo, _> = titan_json::decodifica("{}");
    assert!(lido.is_err());

    // O temporário some com o último clone.
    let caminho = png.caminho().to_path_buf();
    let outro = png.clone();
    drop(png);
    assert!(caminho.exists());
    drop(outro);
    assert!(!caminho.exists());
}

fn envio(partes: &[(&str, Option<&str>, &[u8])]) -> Request<Body> {
    let mut corpo: Vec<u8> = Vec::new();
    for (nome, arquivo, conteudo) in partes {
        corpo.extend_from_slice(b"--fronteira\r\n");
        match arquivo {
            Some(a) => corpo.extend_from_slice(
                format!(
                    "Content-Disposition: form-data; name=\"{nome}\"; filename=\"{a}\"\r\n\
                     Content-Type: text/html\r\n\r\n"
                )
                .as_bytes(),
            ),
            None => corpo
                .extend_from_slice(format!("Content-Disposition: form-data; name=\"{nome}\"\r\n\r\n").as_bytes()),
        }
        corpo.extend_from_slice(conteudo);
        corpo.extend_from_slice(b"\r\n");
    }
    corpo.extend_from_slice(b"--fronteira--\r\n");
    Request::builder()
        .method("POST")
        .uri("/recibos")
        .header("content-type", "multipart/form-data; boundary=fronteira")
        .header("content-length", corpo.len())
        .body(Body::from(corpo))
        .expect("monta o envio")
}

/// Um corpo em pedaços, como a rede o entrega.
struct Pedacos(std::vec::IntoIter<Result<axum::body::Bytes, std::convert::Infallible>>);

impl futures_core::Stream for Pedacos {
    type Item = Result<axum::body::Bytes, std::convert::Infallible>;
    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        std::task::Poll::Ready(self.0.next())
    }
}

/// Um teste só para o limite global de envio (o `static` é do processo).
#[tokio::test]
async fn o_envio_multipart_vira_formulario_e_arquivos() {
    use axum::extract::FromRequest;
    let png: &[u8] = b"\x89PNG\r\n\x1a\nconteudo-da-imagem";
    let PedidoComArquivos(p) = PedidoComArquivos::from_request(
        envio(&[
            ("descricao", None, "Almoço".as_bytes()),
            ("foto", Some("recibo.png"), png),
            ("nada", Some(""), b""),
            ("anexos", Some("a.pdf"), b"%PDF-1.4"),
            ("anexos", Some("b.txt"), b"texto"),
        ]),
        &(),
    )
    .await
    .unwrap_or_else(|r| panic!("lê o envio: {}", String::from_utf8_lossy(r.corpo())));
    assert!(p.e_formulario());
    let mut erros = HashMap::new();
    assert_eq!(p.formulario::<String>("descricao", &mut erros).as_deref(), Some("Almoço"));
    let foto: Arquivo = p.arquivo("foto", &mut erros).expect("a foto");
    assert_eq!((foto.nome(), foto.tipo(), foto.tamanho()), ("recibo.png", "image/png", png.len() as u64));
    assert_eq!(std::fs::read(foto.caminho()).expect("o temporário"), png);
    let nada: Option<Option<Arquivo>> = p.arquivo("nada", &mut erros);
    assert_eq!(nada, Some(None), "o input sem arquivo escolhido não veio");
    let anexos: Vec<Arquivo> = p.arquivo("anexos", &mut erros).expect("os anexos");
    let tipos: Vec<&str> = anexos.iter().map(|a| a.tipo()).collect();
    assert_eq!(tipos, ["application/pdf", "text/plain"]);
    assert!(p.arquivo::<Arquivo>("nada", &mut erros).is_none());
    assert_eq!(erros["nada"], "obrigatório");
    let caminho = foto.caminho().to_path_buf();
    drop((p, foto, anexos));
    assert!(!caminho.exists(), "o temporário some com o pedido");

    // O limite: pelo `Content-Length`, e pelo que chega sem ele.
    crate::arquivo::define_limite_de_envio(64);
    let grande = vec![b'x'; 100];
    let r = PedidoComArquivos::from_request(envio(&[("foto", Some("a.txt"), &grande)]), &())
        .await
        .err()
        .expect("413");
    assert_eq!(r.status(), 413);
    assert_eq!(String::from_utf8_lossy(r.corpo()), r#"{"erro":"o envio passa de 64 bytes."}"#);
    let mut sem_tamanho = envio(&[("foto", Some("a.txt"), &grande)]);
    sem_tamanho.headers_mut().remove("content-length");
    let r = PedidoComArquivos::from_request(sem_tamanho, &()).await.err().expect("413");
    assert_eq!(r.status(), 413);
    crate::arquivo::esquece_limite_de_envio();

    // O `_metodo` do `<form acao>`, o primeiro campo do envio: troca o método
    // sem ler o corpo inteiro, e o corpo chega igual.
    async fn metodo(req: Request<Body>) -> String {
        let marcado = req.extensions().get::<MetodoDoFormulario>().is_some();
        let metodo = req.method().clone();
        let bytes = http_body_util::BodyExt::collect(req.into_body()).await.expect("corpo").to_bytes();
        format!("{metodo} {marcado} {}", bytes.len())
    }
    let grande = vec![b'x'; 300_000];
    for (partes, esperado) in [
        (vec![("_metodo", None, &b"PUT"[..]), ("foto", Some("a.txt"), &grande[..])], "PUT true"),
        (vec![("_metodo", None, &b"delete"[..])], "DELETE true"),
        (vec![("_metodo", None, &b"GET"[..])], "POST false"),
        (vec![("foto", Some("a.txt"), &grande[..]), ("_metodo", None, &b"PUT"[..])], "POST false"),
        (vec![("_metodo", Some("x"), &b"PUT"[..])], "POST false"),
    ] {
        let req = envio(&partes);
        let tamanho = req.headers()["content-length"].to_str().expect("tamanho").to_string();
        // Em pedaços de 7 bytes, a fronteira chega partida.
        let bytes = http_body_util::BodyExt::collect(req.into_body()).await.expect("corpo").to_bytes();
        for passo in [7, bytes.len()] {
            let pedacos: Vec<Result<axum::body::Bytes, std::convert::Infallible>> =
                bytes.chunks(passo).map(|c| Ok(axum::body::Bytes::copy_from_slice(c))).collect();
            let req = Request::builder()
                .method("POST")
                .uri("/x")
                .header("content-type", "multipart/form-data; boundary=fronteira")
                .body(Body::from_stream(Pedacos(pedacos.into_iter())))
                .expect("req");
            let app = Router::new()
                .fallback(metodo)
                .layer(axum::middleware::from_fn(sobrepoe_metodo));
            let r = app.oneshot(req).await.expect("responde");
            assert_eq!(corpo(r).await, format!("{esperado} {tamanho}"));
        }
    }

    // Malformado: 400. E um corpo que não é multipart segue o `Pedido`.
    let quebrado = Request::builder()
        .method("POST")
        .uri("/x")
        .header("content-type", "multipart/form-data; boundary=fronteira")
        .body(Body::from("--fronteira\r\nsem cabeçalho"))
        .expect("req");
    let r = PedidoComArquivos::from_request(quebrado, &()).await.err().expect("400");
    assert_eq!(r.status(), 400);
    let PedidoComArquivos(p) = PedidoComArquivos::from_request(formulario("POST", "/x", "a=1"), &())
        .await
        .unwrap_or_else(|_| panic!("formulário"));
    assert_eq!(p.formulario::<i64>("a", &mut erros), Some(1));
}
