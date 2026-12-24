use super::*;
use axum::body::Body;
use axum::extract::Request;
use axum::response::IntoResponse;
use axum::routing::get;
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;

#[path = "../tests/apoio/provedor_falso.rs"]
pub(crate) mod provedor_falso;
use provedor_falso::ProvedorFalso;

/// O programa: a ida e a volta, como o servidor gerado as chama.
fn app() -> axum::Router {
    fn resposta(r: Result<Resposta, Erro>) -> axum::response::Response {
        match r {
            Ok(r) => r.into_response(),
            Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.mensagem).into_response(),
        }
    }
    let rotas = axum::Router::new()
        .route("/vai/{provedor}", get(|axum::extract::Path(p): axum::extract::Path<String>| async move { resposta(inicia(&p, "/volta").await) }))
        .route(
            "/volta",
            get(|req: Request| async move {
                let (partes, _) = req.into_parts();
                let quem = conclui(&mut Requisicao::de_partes(&partes)).await;
                resposta(quem.map(|i| match i {
                    Some(i) => titan_web::texto(&format!("{i:?}")),
                    None => titan_web::texto("ninguém"),
                }))
            }),
        );
    titan_web::app(rotas)
}

async fn pede(app: &axum::Router, caminho: &str, cookie: &str) -> (u16, axum::http::HeaderMap, String) {
    let pedido = Request::builder().uri(caminho).header("cookie", cookie).body(Body::empty()).expect("pedido");
    let r = app.clone().oneshot(pedido).await.expect("resposta");
    let (partes, corpo) = r.into_parts();
    let corpo = corpo.collect().await.expect("corpo").to_bytes();
    (partes.status.as_u16(), partes.headers, String::from_utf8_lossy(&corpo).into_owned())
}

fn cookie(cabecalhos: &axum::http::HeaderMap) -> String {
    let c = cabecalhos.get("set-cookie").expect("a sessão mudou").to_str().expect("texto");
    c.split(';').next().expect("par").to_string()
}

/// O caminho de volta, sem o endereço do programa.
fn caminho(volta: &str) -> &str {
    &volta[volta.find("/volta").expect("a rota de volta")..]
}

/// A ida e a volta inteiras, e tudo o que não deixa entrar.
#[tokio::test(flavor = "multi_thread")]
async fn a_ida_e_a_volta() {
    let p = ProvedorFalso::sobe();
    let emissor: &'static str = p.emissor.clone().leak();
    let declarado = Declarado { nome: "loja", emissor: Some(emissor), cliente: Some("site"), escopos: "openid email profile" };
    let provedor = Provedor::novo(&declarado, |n| (n == "TITAN_OIDC_LOJA_SEGREDO").then(|| "s3gr: do+%/é".to_string())).expect("configura");
    let fora = Provedor::novo(&Declarado { nome: "fora", emissor: Some("http://127.0.0.1:1"), ..declarado }, |_| None).expect("configura");
    assert!(PROVEDORES.set(vec![provedor, fora]).is_ok());
    let app = app();
    let vai = async || {
        let (st, cab, corpo) = pede(&app, "/vai/loja", "").await;
        assert_eq!(st, 303, "{corpo}");
        (cab["location"].to_str().expect("texto").to_string(), cookie(&cab))
    };

    let (endereco, sessao) = vai().await;
    assert!(endereco.contains("&redirect_uri=http%3A%2F%2F127.0.0.1%3A8000%2Fvolta&"), "{endereco}");
    assert!(endereco.ends_with("&code_challenge_method=S256&ui_locales=pt-BR"), "{endereco}");
    let volta = p.entra(&endereco);
    let (st, cab, corpo) = pede(&app, caminho(&volta), &sessao).await;
    assert_eq!(st, 200, "{corpo}");
    assert!(
        corpo.starts_with(
            "Identidade { provedor: \"loja\", assunto: \"pessoa-1\", email: Some(\"ana@exemplo.com\"), \
             email_confirmado: true, nome: Some(\"Ana\"), dados: \""
        ) && corpo.contains("grupos"),
        "{corpo}"
    );
    // A tentativa saiu da sessão, e o código já foi.
    assert_eq!(pede(&app, caminho(&volta), &cookie(&cab)).await.2, "ninguém");
    // Com o cookie de antes, a tentativa ainda está lá; o código, não.
    assert_eq!(pede(&app, caminho(&volta), &sessao).await.2, "ninguém");
    // Os endereços e as chaves foram lidos uma vez.
    let vezes = |oque: &str| p.estado().pedidos.iter().filter(|x| *x == oque).count();
    assert_eq!((vezes("GET /.well-known/openid-configuration"), vezes("GET /chaves"), vezes("POST /token")), (1, 1, 2));

    // Outra pessoa abre a volta (login CSRF), e as voltas que não são de uma
    // entrada que deu certo.
    let (endereco, sessao) = vai().await;
    let volta = p.entra(&endereco);
    assert_eq!(pede(&app, caminho(&volta), "").await.2, "ninguém");
    let (outro, _) = vai().await;
    let da_outra = p.entra(&outro);
    assert_eq!(pede(&app, caminho(&da_outra), &sessao).await.2, "ninguém");
    let state = volta.split("state=").nth(1).expect("state").split('&').next().expect("valor");
    for (query, status, esperado) in [
        (String::new(), 200, "ninguém"),
        ("state=".into(), 200, "ninguém"),
        (format!("state={state}"), 200, "ninguém"),
        (format!("state={state}&error=access_denied"), 200, "ninguém"),
        (format!("state={state}&code=inventado"), 200, "ninguém"),
        (format!("state={state}&code=x&iss=https%3A%2F%2Foutro"), 500, "oidc.conclui: a volta diz ser de outro emissor (https://outro)."),
    ] {
        let (st, _, corpo) = pede(&app, &format!("/volta?{query}"), &sessao).await;
        assert_eq!((st, corpo.as_str()), (status, esperado), "{query}");
    }
    assert_eq!(pede(&app, caminho(&volta), &sessao).await.0, 200);

    // O provedor trocou de chave: as novas são lidas na hora.
    p.estado().troca_de_chave("k2");
    let (endereco, sessao) = vai().await;
    let volta = p.entra(&endereco);
    let (st, _, corpo) = pede(&app, caminho(&volta), &sessao).await;
    assert!(st == 200 && corpo.starts_with("Identidade"), "{corpo}");
    assert_eq!(vezes("GET /chaves"), 2);

    // Um token que não vale é erro, e não "ninguém".
    p.estado().ajuste = Box::new(|d| d["aud"] = json!("outro"));
    let (endereco, sessao) = vai().await;
    let volta = p.entra(&endereco);
    let (st, _, corpo) = pede(&app, caminho(&volta), &sessao).await;
    assert_eq!((st, corpo.as_str()), (500, "oidc.conclui: o token do provedor 'loja' não vale: ele foi feito para outro cliente."));

    // O segredo que o provedor não aceita.
    p.estado().segredo = Some("mudou".to_string());
    let (endereco, sessao) = vai().await;
    let volta = p.entra(&endereco);
    let (st, _, corpo) = pede(&app, caminho(&volta), &sessao).await;
    assert!(st == 500 && corpo.ends_with("Confira o `cliente` e o TITAN_OIDC_LOJA_SEGREDO."), "{corpo}");

    // O provedor fora do ar, e o que não existe.
    let (st, _, corpo) = pede(&app, "/vai/fora", "").await;
    assert!(st == 500 && corpo.starts_with("oidc.inicia: GET http://127.0.0.1:1/.well-known/"), "{corpo}");
    assert!(pede(&app, "/vai/nenhum", "").await.2.contains("declare a seção [web.oidc.nenhum]"));
}

/// O segredo no corpo, o cliente sem segredo, e o provedor que diz ser outro.
#[tokio::test(flavor = "multi_thread")]
async fn as_formas_do_cliente_e_o_emissor() {
    for (segredo, forma) in [(Some("s&=gredo"), "client_secret_post"), (Some("s:%"), "client_secret_basic"), (None, "client_secret_basic")] {
        let p = ProvedorFalso::sobe();
        {
            let mut e = p.estado();
            e.segredo = segredo.map(str::to_string);
            e.forma = forma;
        }
        let declarado = Declarado { nome: "x", emissor: Some(p.emissor.clone().leak()), cliente: Some("site"), escopos: "openid" };
        let provedor = Provedor::novo(&declarado, |n| (n == "TITAN_OIDC_X_SEGREDO").then(|| segredo.map(str::to_string)).flatten()).expect("configura");
        let t = Tentativa::nova("x", "/volta", agora()).expect("tentativa");
        let endereco = format!(
            "{}/autoriza?response_type=code&client_id=site&scope=openid&redirect_uri=http://a/volta&code_challenge_method=S256&state={}&nonce={}&code_challenge={}",
            p.emissor, t.state(), t.nonce(), t.desafio()
        );
        let volta = p.entra(&endereco);
        let codigo = volta.split("code=").nth(1).expect("código").split('&').next().expect("valor");
        let token = provedor.troca(codigo, "http://a/volta", &t.verificador()).await.expect("troca").expect("token");
        assert_eq!(provedor.confere(&token, &t.nonce()).await.expect("vale")["name"], "Ana");
        assert_eq!(provedor.troca(codigo, "http://a/volta", &t.verificador()).await, Ok(None));
    }
    // `localhost` no lugar do `127.0.0.1`: o documento é de outro emissor.
    let p = ProvedorFalso::sobe();
    let outro = p.emissor.replace("127.0.0.1", "localhost");
    let declarado = Declarado { nome: "x", emissor: Some(outro.leak()), cliente: Some("site"), escopos: "openid" };
    let provedor = Provedor::novo(&declarado, |_| None).expect("configura");
    let erro = provedor.descoberta().await.err().expect("outro emissor");
    assert!(erro.contains("os dois precisam ser iguais"), "{erro}");
}

#[test]
fn a_tentativa_na_sessao() {
    let t = Tentativa::nova("loja", "/entrar/volta com espaço", 1000).expect("tentativa");
    let lida = Tentativa::da_sessao(&t.para_a_sessao()).expect("lê");
    assert_eq!((lida.provedor.as_str(), lida.expira, lida.volta.as_str()), ("loja", 1600, "/entrar/volta com espaço"));
    assert_eq!((lida.state(), lida.nonce(), lida.desafio()), (t.state(), t.nonce(), t.desafio()));
    // Do PKCE: entre 43 e 128 letras.
    assert_eq!(t.verificador().len(), 43);
    let todos = [t.state(), t.nonce(), t.verificador(), t.desafio(), t.segredo.clone()];
    assert_eq!(todos.iter().collect::<std::collections::HashSet<_>>().len(), 5);
    assert!(t.e_desta(&t.state()) && !t.e_desta(&t.nonce()) && !t.e_desta("") && !t.e_desta("é"));
    for torto in ["", "loja", "loja x segredo /v", "loja 1 segredo"] {
        assert!(Tentativa::da_sessao(torto).is_none(), "{torto}");
    }
}

#[test]
fn a_identidade_com_o_que_o_provedor_mandou() {
    let i = identidade("x", &json!({"sub": "1", "preferred_username": "ana", "email": " ", "email_verified": "true"}));
    assert_eq!((i.nome.as_deref(), i.email, i.email_confirmado), (Some("ana"), None, true));
    let i = identidade("x", &json!({"sub": "1", "name": "", "email": "a@b.c", "email_verified": 1}));
    assert_eq!((i.nome, i.email.as_deref(), i.email_confirmado), (None, Some("a@b.c"), false));
}
