//! O servidor: os middlewares padrão e o laço de `iniciar` (T127).

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::extract::Request;
use axum::http::{HeaderName, HeaderValue, Method, header};
use axum::middleware::Next;
use axum::response::Response;
use tower_http::compression::CompressionLayer;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::request_id::{
    MakeRequestId, PropagateRequestIdLayer, RequestId, SetRequestIdLayer,
};
use tower_http::set_header::SetResponseHeaderLayer;

use crate::Resposta;

/// O maior corpo de requisição aceito (2 MiB). Acima disso, 413.
pub const LIMITE_DO_CORPO: usize = 2 * 1024 * 1024;

/// O estado do programa (T126) entre requisições: um lock que serializa as
/// requisições que o usam. As que não usam não passam por ele.
pub type Compartilhado<S> = Arc<tokio::sync::Mutex<S>>;

/// Embrulha o estado inicial do programa para o servidor.
pub fn compartilhar<S>(estado: S) -> Compartilhado<S> {
    Arc::new(tokio::sync::Mutex::new(estado))
}

/// O aplicativo completo: as rotas do programa e os middlewares padrão, de
/// fora para dentro. Por fora de todos ficam a saúde e a prontidão
/// ([`crate::prontidao`]).
///
/// 1. id da requisição (`X-Request-Id`: o do cliente, ou um novo), devolvido
///    na resposta;
/// 2. log estruturado, uma linha JSON em stderr por requisição;
/// 3. cabeçalhos de segurança, se a rota não os definiu;
/// 4. CORS, só se `TITAN_CORS` disser quais origens (`*` ou uma lista
///    separada por vírgula); sem ele, só a mesma origem;
/// 5. compressão gzip, quando o cliente aceita;
/// 6. limite do corpo ([`LIMITE_DO_CORPO`]).
pub fn app(rotas: Router) -> Router {
    app_com_erros(rotas, crate::erros::PaginasDeErro::PADRAO)
}

/// O [`app`] com as páginas de erro do programa (T166): as `rotas api`, que
/// respondem JSON, e a página de `erro -> f`.
pub fn app_com_erros(rotas: Router, erros: crate::erros::PaginasDeErro) -> Router {
    let x_request_id = HeaderName::from_static("x-request-id");
    let mut app = rotas
        // T167 (ASVS V14.4.1): o caminho que não existe responde com corpo
        // e `Content-Type`, como os outros erros.
        .fallback(|| async { crate::nao_encontrado() })
        // T160: a sessão da requisição, aberta só se o programa a usar.
        .layer(axum::middleware::from_fn(crate::sessao::camada))
        // T161: a alteração de outro site para aqui, e o HSTS.
        .layer(axum::middleware::from_fn(confere_origem))
        // T164: o redirecionamento do envio pelo `formulario.js`.
        .layer(axum::middleware::from_fn(envio_do_runtime))
        // T175: com rota que recebe arquivo, o maior dos limites; as outras
        // rotas leem até `LIMITE_DO_CORPO` por conta própria.
        .layer(RequestBodyLimitLayer::new(crate::arquivo::limite_da_camada()))
        // T166: o erro vira página para quem pede HTML. Fica por fora da
        // sessão, da origem e do limite do corpo, para pegar o 403 e o 413
        // deles, e por dentro da compressão, para ler o corpo sem ela.
        .layer(axum::middleware::from_fn_with_state(erros, crate::erros::camada))
        .layer(CompressionLayer::new());
    if let Some(cors) = cors_de(std::env::var("TITAN_CORS").ok().as_deref()) {
        app = app.layer(cors);
    }
    for (nome, valor) in CABECALHOS_DE_SEGURANCA {
        app = app.layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static(nome),
            HeaderValue::from_static(valor),
        ));
    }
    let app = app
        .layer(axum::middleware::from_fn(registra))
        .layer(PropagateRequestIdLayer::new(x_request_id.clone()))
        .layer(SetRequestIdLayer::new(x_request_id, IdSequencial));
    // T159: o `_metodo` troca o método **antes** do roteamento. Um
    // middleware em `Router::layer` roda depois dele; num roteador por fora,
    // sem rotas, com o app como `fallback`, roda antes.
    let app = Router::new()
        .fallback_service(app)
        .layer(axum::middleware::from_fn(sobrepoe_metodo));
    crate::prontidao::por_fora(app)
}

/// O `_metodo` de um formulário (T159): um POST com o corpo
/// `application/x-www-form-urlencoded` e `_metodo=PUT`, `PATCH` ou `DELETE`
/// (sem diferenciar maiúsculas) chega às rotas com esse método, e com a
/// marca de que veio assim. É o `@method` do Laravel: o formulário HTML só
/// sabe GET e POST. O corpo é lido aqui e devolvido intacto; com o
/// `Content-Length` acima do limite (o do navegador), segue como veio, e o
/// app responde 413, com a página de erro (T166). O corpo sem tamanho que
/// passa do limite (o de um cliente que não é o navegador) para aqui.
pub async fn sobrepoe_metodo(req: Request, next: Next) -> Response {
    use axum::response::IntoResponse;
    let grande_demais = req
        .headers()
        .get(axum::http::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse::<usize>().ok())
        .is_some_and(|n| n > LIMITE_DO_CORPO);
    // T175: num envio de arquivo, o `_metodo` é o primeiro campo, e o corpo
    // segue sem ser lido inteiro aqui.
    if req.method() == Method::POST
        && let Some(fronteira) = crate::arquivo::fronteira(req.headers())
    {
        let (mut partes, corpo) = req.into_parts();
        let (metodo, corpo) = crate::arquivo::metodo_do_envio(corpo, &fronteira).await;
        troca_metodo(&mut partes, metodo.as_deref());
        return next.run(Request::from_parts(partes, corpo)).await;
    }
    if req.method() != Method::POST || !crate::e_tipo_formulario(req.headers()) || grande_demais {
        return next.run(req).await;
    }
    let (mut partes, corpo) = req.into_parts();
    let bytes = match http_body_util::BodyExt::collect(http_body_util::Limited::new(corpo, LIMITE_DO_CORPO)).await {
        Ok(b) => b.to_bytes(),
        Err(_) => {
            return crate::erro_json(413, &format!("o corpo da requisição passa de {LIMITE_DO_CORPO} bytes."))
                .into_response();
        }
    };
    let metodo = form_urlencoded::parse(&bytes).find(|(k, _)| k == "_metodo").map(|(_, v)| v.into_owned());
    troca_metodo(&mut partes, metodo.as_deref());
    next.run(Request::from_parts(partes, axum::body::Body::from(bytes))).await
}

/// O método do `_metodo` no lugar do POST, com a marca de que veio assim.
fn troca_metodo(partes: &mut axum::http::request::Parts, metodo: Option<&str>) {
    partes.method = match metodo.map(str::to_ascii_uppercase).as_deref() {
        Some("PUT") => Method::PUT,
        Some("PATCH") => Method::PATCH,
        Some("DELETE") => Method::DELETE,
        _ => return,
    };
    partes.extensions.insert(crate::MetodoDoFormulario);
}

/// O aplicativo com a documentação da API (T131): `/openapi.json`, o
/// documento que o compilador gerou das `rotas api`, e `/docs`, a página
/// que o lê. A página é servida daqui mesmo (HTML, JS e CSS), sem CDN e sem
/// nada inline: cabe na CSP `default-src 'self'` dos outros cabeçalhos.
pub fn app_com_documentacao(rotas: Router, openapi: &'static str) -> Router {
    app(com_documentacao(rotas, openapi))
}

/// As rotas da documentação da API (T131), sem o [`app`] em volta: o
/// servidor gerado as junta às suas e chama [`app_com_erros`]. Com
/// `TITAN_DOCS=0` (T193), nenhuma entra.
pub fn com_documentacao(rotas: Router, openapi: &'static str) -> Router {
    // O valor errado para o servidor antes daqui importar (`iniciar`).
    let ligada = documentacao_ligada(std::env::var("TITAN_DOCS").ok().as_deref()).unwrap_or(true);
    if ligada { rotas_da_documentacao(rotas, openapi) } else { rotas }
}

/// `TITAN_DOCS`: a documentação fica no ar, salvo com `0`.
pub(crate) fn documentacao_ligada(valor: Option<&str>) -> Result<bool, String> {
    match valor.map(str::trim) {
        None | Some("" | "1") => Ok(true),
        Some("0") => Ok(false),
        Some(outro) => {
            Err(format!("TITAN_DOCS é 0 (sem `/docs` e `/openapi.json`) ou 1 (com eles), e é '{outro}'."))
        }
    }
}

fn rotas_da_documentacao(rotas: Router, openapi: &'static str) -> Router {
    use axum::routing::get;
    let estatico = |tipo: &'static str, corpo: &'static str| {
        get(move || async move { Resposta::nova(200, tipo, corpo) })
    };
    rotas
        .route("/openapi.json", estatico("application/json", openapi))
        .route(
            "/docs",
            estatico("text/html; charset=utf-8", include_str!("docs/pagina.html")),
        )
        .route(
            "/docs/app.js",
            estatico(
                "text/javascript; charset=utf-8",
                include_str!("docs/app.js"),
            ),
        )
        .route(
            "/docs/estilo.css",
            estatico("text/css; charset=utf-8", include_str!("docs/estilo.css")),
        )
}

/// Os cabeçalhos que toda resposta leva, salvo se a rota definiu outro.
/// A CSP só permite o que vem da própria origem: nada inline, nada de CDN.
const CABECALHOS_DE_SEGURANCA: &[(&str, &str)] = &[
    ("x-content-type-options", "nosniff"),
    ("x-frame-options", "DENY"),
    ("referrer-policy", "strict-origin-when-cross-origin"),
    ("cross-origin-opener-policy", "same-origin"),
    ("content-security-policy", CSP),
    // T161: nenhum recurso sensível do navegador, salvo se a rota disser.
    (
        "permissions-policy",
        "accelerometer=(), camera=(), geolocation=(), gyroscope=(), magnetometer=(), microphone=(), payment=(), usb=()",
    ),
];

/// O HSTS (T161), fora do loopback: o navegador só o aceita por HTTPS, e
/// atrás do proxy de TLS é por HTTPS que ele chega.
const HSTS: &str = "max-age=31536000; includeSubDomains";

/// As origens de `TITAN_CORS`, para a conferência de origem: `None` sem
/// CORS, `Some(vazio)` com `*` (qualquer uma).
static ORIGENS_DO_CORS: std::sync::LazyLock<Option<Vec<String>>> = std::sync::LazyLock::new(|| {
    let valor = std::env::var("TITAN_CORS").ok()?;
    let valor = valor.trim();
    if valor.is_empty() {
        return None;
    }
    if valor == "*" {
        return Some(Vec::new());
    }
    Some(valor.split(',').map(|o| o.trim().to_ascii_lowercase()).filter(|o| !o.is_empty()).collect())
});

/// T164: o envio de formulário pelo `formulario.js` (`X-Titan-Form: 1`)
/// não segue o redirecionamento: o `fetch` o seguiria sozinho, e a página
/// de destino consumiria o flash antes de o navegador ir até ela. O 3xx com
/// `Location` vira `204` com `X-Titan-Destino`, e o runtime navega.
pub(crate) async fn envio_do_runtime(req: Request, next: Next) -> Response {
    let do_runtime = req.headers().get("x-titan-form").is_some_and(|v| v == "1");
    let mut resposta = next.run(req).await;
    if do_runtime
        && resposta.status().is_redirection()
        && let Some(destino) = resposta.headers_mut().remove(axum::http::header::LOCATION)
    {
        *resposta.status_mut() = axum::http::StatusCode::NO_CONTENT;
        resposta.headers_mut().insert(HeaderName::from_static("x-titan-destino"), destino);
        *resposta.body_mut() = axum::body::Body::empty();
    }
    resposta
}

/// O `host[:porta]` sem a porta padrão, em minúsculas.
pub(crate) fn sem_porta_padrao(host: &str) -> String {
    let host = host.to_ascii_lowercase();
    for padrao in [":80", ":443"] {
        if let Some(h) = host.strip_suffix(padrao) {
            return h.to_string();
        }
    }
    host
}

/// T161: a alteração (POST, PUT, PATCH, DELETE) vinda de outro site é 403
/// antes de chegar à rota. Outro site é o `Sec-Fetch-Site: cross-site`, ou
/// um `Origin` cujo host não é o da requisição e que o `TITAN_CORS` não
/// libera. Sem `Origin` (um cliente que não é navegador), segue. Fora do
/// loopback, a resposta leva o HSTS.
pub(crate) async fn confere_origem(req: Request, next: Next) -> Response {
    use axum::response::IntoResponse;
    let loopback = crate::sessao::e_loopback(&req);
    let altera = matches!(*req.method(), Method::POST | Method::PUT | Method::PATCH | Method::DELETE);
    if altera {
        let cabecalho = |nome: &str| req.headers().get(nome).and_then(|v| v.to_str().ok()).map(str::to_string);
        let origem = cabecalho("origin");
        let liberada = |o: &str| match &*ORIGENS_DO_CORS {
            Some(lista) => lista.is_empty() || lista.iter().any(|x| x == &o.to_ascii_lowercase()),
            None => false,
        };
        let de_fora = match &origem {
            Some(o) => {
                let host = cabecalho("host").unwrap_or_default();
                let do_origin = o.split_once("://").map(|(_, h)| h).unwrap_or("");
                o == "null" || (sem_porta_padrao(do_origin) != sem_porta_padrao(&host) && !liberada(o))
            }
            None => false,
        };
        let cruzada = cabecalho("sec-fetch-site").as_deref() == Some("cross-site")
            && !origem.as_deref().is_some_and(liberada);
        if de_fora || cruzada {
            return crate::erro_json(
                403,
                "esta alteração veio de outro site (`Origin` ou `Sec-Fetch-Site`), e só a própria \
                 página pode fazê-la.",
            )
            .into_response();
        }
    }
    let mut resposta = next.run(req).await;
    if !loopback && !resposta.headers().contains_key("strict-transport-security") {
        resposta
            .headers_mut()
            .insert(HeaderName::from_static("strict-transport-security"), HeaderValue::from_static(HSTS));
    }
    resposta
}

/// A CSP padrão: só o que vem da própria origem, nada inline, nada de CDN.
const CSP: &str = "default-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'";

/// A CSP de uma página com um script inline conhecido (o importmap, T142):
/// a padrão, com `script-src` liberando a origem e só aquele bloco
/// (`'sha256-...'`). Nada de `unsafe-inline`.
pub(crate) fn csp_com_script(fonte: &str) -> String {
    format!("default-src 'self'; script-src 'self' {fonte}; frame-ancestors 'none'; base-uri 'self'; form-action 'self'")
}

/// `TITAN_CORS`: `None` (ou vazio) não liga o CORS; `*` libera qualquer
/// origem; senão, a lista de origens separadas por vírgula.
pub(crate) fn cors_de(valor: Option<&str>) -> Option<CorsLayer> {
    let valor = valor.map(str::trim).filter(|v| !v.is_empty())?;
    let origens = if valor == "*" {
        AllowOrigin::any()
    } else {
        let lista: Vec<HeaderValue> = valor
            .split(',')
            .filter_map(|o| HeaderValue::from_str(o.trim()).ok())
            .collect();
        AllowOrigin::list(lista)
    };
    Some(
        CorsLayer::new()
            .allow_origin(origens)
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
            ])
            .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION]),
    )
}

/// Ids de requisição curtos e únicos no processo: o instante de partida e um
/// contador, em hexadecimal.
#[derive(Clone, Default)]
struct IdSequencial;

static PARTIDA: std::sync::LazyLock<u64> = std::sync::LazyLock::new(|| {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
});
static PROXIMO_ID: AtomicU64 = AtomicU64::new(1);

impl MakeRequestId for IdSequencial {
    fn make_request_id<B>(&mut self, _req: &axum::http::Request<B>) -> Option<RequestId> {
        let n = PROXIMO_ID.fetch_add(1, Ordering::Relaxed);
        let id = format!("{:x}-{n:x}", *PARTIDA);
        HeaderValue::from_str(&id).ok().map(RequestId::new)
    }
}

fn agora_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// O log de cada requisição: uma linha JSON em stderr.
async fn registra(req: Request, next: Next) -> Response {
    let inicio = Instant::now();
    let metodo = req.method().to_string();
    let caminho = req.uri().path().to_string();
    let id = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let resposta = next.run(req).await;
    let linha = serde_json::json!({
        "ts": agora_ms() as u64,
        "nivel": if resposta.status().is_server_error() { "erro" } else { "info" },
        "id": id,
        "metodo": metodo,
        "caminho": caminho,
        "status": resposta.status().as_u16(),
        "ms": (inicio.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
    });
    eprintln!("{linha}");
    resposta
}

/// Um aviso no log, uma vez (o que o operador precisa saber, sem ser erro).
pub fn registra_aviso(mensagem: &str) {
    let linha = serde_json::json!({
        "ts": agora_ms() as u64,
        "nivel": "aviso",
        "aviso": mensagem,
    });
    eprintln!("{linha}");
}

/// Uma linha do log de uma tarefa (T178): `nivel`, o nome, o id, a tentativa
/// e o que mais `campos` trouxer.
pub fn registra_tarefa(nivel: &str, nome: &str, id: i64, tentativa: i64, campos: &[(&str, serde_json::Value)]) {
    let mut linha = serde_json::json!({
        "ts": agora_ms() as u64,
        "nivel": nivel,
        "tarefa": nome,
        "id": id.to_string(),
        "tentativa": tentativa,
    });
    for (campo, valor) in campos {
        linha[*campo] = valor.clone();
    }
    eprintln!("{linha}");
}

/// O log do erro que virou 500 (o cliente só recebe o id).
pub(crate) fn registra_erro(id: &str, mensagem: &str) {
    let linha = serde_json::json!({
        "ts": agora_ms() as u64,
        "nivel": "erro",
        "id": id,
        "erro": mensagem,
    });
    eprintln!("{linha}");
}

/// Sobe o servidor e só volta quando ele para (Ctrl+C ou SIGTERM, com as
/// requisições em andamento terminando antes).
///
/// O endereço vem de `TITAN_ENDERECO` (padrão `127.0.0.1:8000`; a porta 0
/// escolhe uma livre). A primeira linha do stdout diz onde ele ouve, para
/// quem o sobe (os testes, o `titan servir`) saber a porta.
///
/// Também liga o modo servidor do runtime: um erro de execução de uma
/// requisição vira 500 dela, e não o fim do processo.
pub fn iniciar(app: Router) {
    iniciar_com(app, async { Ok(()) })
}

/// [`iniciar`], com um preparo que roda no executor do servidor antes de
/// ouvir (T152: abrir o banco). Se ele falhar, o processo sai com 1 e a
/// mensagem, antes da linha "ouvindo": um `TITAN_BANCO_URL` errado aparece
/// ao subir, e não na primeira requisição.
pub fn iniciar_com(app: Router, preparo: impl std::future::Future<Output = Result<(), String>>) {
    iniciar_com_fundo(app, preparo, async {});
}

/// Quanto o processo espera o trabalho de fundo terminar, depois de parar
/// de atender: menos que os 10 s que o Docker dá antes de matar.
const ESPERA_DO_FUNDO: std::time::Duration = std::time::Duration::from_secs(8);

/// O modo servidor e o executor, comuns ao servidor e ao `trabalhar`.
fn prepara_executor() -> tokio::runtime::Runtime {
    titan_runtime::ativar_modo_servidor();
    std::panic::set_hook(Box::new(|info| {
        // O erro do Titan já é registrado pelo handler, com o id.
        if info
            .payload()
            .downcast_ref::<titan_runtime::ErroDeExecucao>()
            .is_none()
        {
            registra_erro("", &format!("{info}"));
        }
    }));
    match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(e) => e,
        Err(e) => sair(&format!("não foi possível iniciar o executor do servidor: {e}")),
    }
}

/// [`iniciar_com`], com um trabalho de fundo (T178: as tarefas), que começa
/// quando o servidor já ouve. Ele observa a [`parada`]: quando o processo
/// manda parar, tem [`ESPERA_DO_FUNDO`] para terminar o que faz.
pub fn iniciar_com_fundo(
    app: Router,
    preparo: impl std::future::Future<Output = Result<(), String>>,
    fundo: impl std::future::Future<Output = ()> + Send + 'static,
) {
    let executor = prepara_executor();
    let endereco = std::env::var("TITAN_ENDERECO").unwrap_or_else(|_| "127.0.0.1:8000".to_string());
    // T160: um `TITAN_SEGREDO` curto é erro ao subir, e não na primeira
    // sessão.
    if let Some(mensagem) = crate::sessao::confere_segredo() {
        sair(&mensagem);
    }
    // T170: uma faixa errada em `TITAN_PROXIES` também.
    if let Some(mensagem) = crate::ip::confere_proxies() {
        sair(&mensagem);
    }
    // T180: o teto do cache também.
    if let Some(mensagem) = crate::cache::confere_teto() {
        sair(&mensagem);
    }
    // T193: e o que diz se a documentação entra, e quanto esperar no fim.
    if let Err(mensagem) = documentacao_ligada(std::env::var("TITAN_DOCS").ok().as_deref()) {
        sair(&mensagem);
    }
    let espera = match crate::prontidao::espera_ao_parar(std::env::var("TITAN_ESPERA_AO_PARAR").ok().as_deref()) {
        Ok(espera) => espera,
        Err(mensagem) => sair(&mensagem),
    };
    executor.block_on(async move {
        if let Err(mensagem) = preparo.await {
            sair(&mensagem);
        }
        let ouvinte = match tokio::net::TcpListener::bind(&endereco).await {
            Ok(o) => o,
            Err(e) => sair(&format!("não foi possível ouvir em {endereco}: {e}")),
        };
        let local: SocketAddr = match ouvinte.local_addr() {
            Ok(a) => a,
            Err(e) => sair(&format!("não foi possível ler o endereço do servidor: {e}")),
        };
        crate::url::define_local(local);
        println!("Titan Web ouvindo em http://{local}");
        use std::io::Write;
        let _ = std::io::stdout().flush();
        tokio::spawn(async move {
            sinal_de_parada().await;
            // T193: primeiro o `/_titan/pronto` cai, e o servidor segue
            // atendendo enquanto o proxy deixa de mandar gente. Um segundo
            // sinal não espera.
            crate::prontidao::vai_parar();
            tokio::select! {
                () = tokio::time::sleep(espera) => {},
                () = sinal_de_parada(), if !espera.is_zero() => {},
            }
            PARADA.send_replace(true);
        });
        let fundo = tokio::spawn(fundo);
        // O endereço da conexão vai nas extensões da requisição (T170,
        // `req:ip()`).
        let app = app.into_make_service_with_connect_info::<SocketAddr>();
        if let Err(e) = axum::serve(ouvinte, app)
            .with_graceful_shutdown(parada())
            .await
        {
            sair(&format!("o servidor parou com erro: {e}"));
        }
        let _ = tokio::time::timeout(ESPERA_DO_FUNDO, fundo).await;
    });
}

/// `./app trabalhar` (T178): o trabalho de fundo sem o servidor, até a
/// parada. A primeira linha do stdout diz que ele começou.
pub fn trabalhar(
    preparo: impl std::future::Future<Output = Result<(), String>>,
    fundo: impl std::future::Future<Output = ()> + Send + 'static,
) {
    prepara_executor().block_on(async move {
        if let Err(mensagem) = preparo.await {
            sair(&mensagem);
        }
        println!("Titan Web trabalhando na fila de tarefas");
        use std::io::Write;
        let _ = std::io::stdout().flush();
        tokio::spawn(async {
            sinal_de_parada().await;
            PARADA.send_replace(true);
        });
        let fundo = tokio::spawn(fundo);
        parada().await;
        let _ = tokio::time::timeout(ESPERA_DO_FUNDO, fundo).await;
    });
}

static PARADA: std::sync::LazyLock<tokio::sync::watch::Sender<bool>> =
    std::sync::LazyLock::new(|| tokio::sync::watch::Sender::new(false));

/// Volta quando o processo recebe a ordem de parar (Ctrl+C ou SIGTERM), ou
/// na hora, se ela já veio.
pub async fn parada() {
    let mut recebe = PARADA.subscribe();
    let _ = recebe.wait_for(|parou| *parou).await;
}

/// `./app semear` (T154): roda `sementes` (abrir o banco, conferir as
/// migrações e chamar a `semear()`) no executor do servidor, e devolve o
/// código de saída: 0 com "sementes plantadas.", 1 com a mensagem.
pub fn semear(sementes: impl std::future::Future<Output = Result<(), String>>) -> i32 {
    titan_runtime::ativar_modo_servidor();
    // O erro de execução volta como mensagem, pelo `protegido`: o gancho
    // padrão o escreveria de novo, com a linha do Rust.
    std::panic::set_hook(Box::new(|info| {
        if info.payload().downcast_ref::<titan_runtime::ErroDeExecucao>().is_none() {
            eprintln!("{info}");
        }
    }));
    let executor = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(e) => e,
        Err(e) => sair(&format!("não foi possível iniciar o executor: {e}")),
    };
    match executor.block_on(sementes) {
        Ok(()) => {
            println!("sementes plantadas.");
            0
        }
        Err(mensagem) => {
            eprintln!("{mensagem}");
            1
        }
    }
}

/// O resultado da `semear()` protegida, como texto: o erro falível com os
/// campos (o 422 de um `criar`), ou o erro de execução. Nada fica gravado:
/// a transação foi desfeita.
pub fn resultado_das_sementes<T>(r: Result<Result<T, titan_runtime::Erro>, String>) -> Result<(), String> {
    let mensagem = match r {
        Ok(Ok(_)) => return Ok(()),
        Ok(Err(erro)) => {
            let mut m = format!("as sementes falharam: {}", erro.mensagem);
            // A do modelo inválido já diz os campos.
            for (campo, texto) in &erro.campos {
                let linha = format!("{campo}: {texto}");
                if !erro.mensagem.contains(&linha) {
                    m.push_str(&format!("\n  {linha}"));
                }
            }
            m
        }
        Err(mensagem) => format!("as sementes falharam: {mensagem}"),
    };
    Err(format!("{mensagem}\nNada foi gravado."))
}

fn sair(mensagem: &str) -> ! {
    eprintln!("{mensagem}");
    std::process::exit(1);
}

async fn sinal_de_parada() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let termina = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let termina = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = termina => {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resultado_das_sementes_em_texto() {
        assert_eq!(resultado_das_sementes::<()>(Ok(Ok(()))), Ok(()));
        let mut invalido = titan_runtime::Erro::novo("o registro de 'Categoria' é inválido: nome: deve ter entre 1 e 60 caracteres.");
        invalido.campos.insert("nome".into(), "deve ter entre 1 e 60 caracteres".into());
        assert_eq!(
            resultado_das_sementes::<()>(Ok(Err(invalido))),
            Err("as sementes falharam: o registro de 'Categoria' é inválido: nome: deve ter entre 1 e 60 caracteres.\n\
                 Nada foi gravado."
                .to_string())
        );
        let mut outro = titan_runtime::Erro::novo("não deu");
        outro.campos.insert("id".into(), "não existe".into());
        assert_eq!(
            resultado_das_sementes::<()>(Ok(Err(outro))),
            Err("as sementes falharam: não deu\n  id: não existe\nNada foi gravado.".to_string())
        );
        assert_eq!(
            resultado_das_sementes::<()>(Err("índice 3 fora da faixa".into())),
            Err("as sementes falharam: índice 3 fora da faixa\nNada foi gravado.".to_string())
        );
    }
}
