use std::sync::{Arc, Mutex};

use super::*;
use titan_web::axum;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

/// O destino do processo nos testes: uma pasta temporária.
fn pasta() -> PathBuf {
    let raiz = std::env::temp_dir().join(format!("titan-arquivos-{}", std::process::id()));
    match DESTINO.get_or_init(|| Destino::Disco(raiz)) {
        Destino::Disco(raiz) => raiz.clone(),
        Destino::S3(_) => unreachable!("os testes usam o disco"),
    }
}

fn png(nome: &str) -> Arquivo {
    Arquivo::de_bytes(nome, PNG).expect("arquivo")
}

async fn responde(r: Resposta) -> (u16, axum::http::HeaderMap, Vec<u8>) {
    use axum::response::IntoResponse;
    let (partes, corpo) = r.into_response().into_parts();
    let corpo = axum::body::to_bytes(corpo, usize::MAX).await.expect("corpo");
    (partes.status.as_u16(), partes.headers, corpo.to_vec())
}

#[tokio::test]
async fn guarda_serve_e_apaga_no_disco() {
    let raiz = pasta();
    let chave = guarda(&mut png("../../Férias \"2026\".png"), "fotos/de-2026").await.expect("guarda");
    assert!(chave_valida(&chave) && chave.starts_with("fotos/de-2026/") && chave.ends_with(".png"), "{chave}");
    let no_disco = raiz.join(&chave);
    assert_eq!(std::fs::read(&no_disco).expect("gravado"), PNG);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let modo = |p: &std::path::Path| std::fs::metadata(p).expect("metadados").permissions().mode() & 0o777;
        assert_eq!((modo(&no_disco), modo(no_disco.parent().expect("pasta"))), (0o600, 0o700));
    }
    assert_eq!(std::fs::read_dir(no_disco.parent().expect("pasta")).expect("lista").count(), 1, "sem provisório");

    let (status, cabecalhos, corpo) = responde(serve(&chave, "../Férias \"2026\".png").await.expect("serve")).await;
    assert_eq!((status, corpo.as_slice()), (200, PNG));
    let c = |n: &str| cabecalhos.get(n).expect(n).to_str().expect("texto");
    assert_eq!(c("content-type"), "image/png");
    assert_eq!(c("content-length"), PNG.len().to_string());
    assert_eq!(
        c("content-disposition"),
        "inline; filename=\"F_rias _2026_.png\"; filename*=UTF-8''F%C3%A9rias%20%222026%22.png"
    );
    assert_eq!(c("x-content-type-options"), "nosniff");
    assert!(c("content-security-policy").starts_with("default-src 'none';") && c("content-security-policy").ends_with("; sandbox"));
    assert_eq!((c("cache-control"), c("etag")), ("private, no-cache", format!("\"{chave}\"").as_str()));

    apaga(&chave).await.expect("apaga");
    assert!(!no_disco.exists());
    apaga(&chave).await.expect("o que não existe não é erro");
    assert_eq!(serve(&chave, "x").await.expect("serve").status(), 404);
}

#[tokio::test]
async fn le_so_texto() {
    pasta();
    let mut csv = Arquivo::de_bytes("a.csv", "dia,valor\n1,2,50 é".as_bytes()).expect("arquivo");
    let chave = guarda(&mut csv, "extratos").await.expect("guarda");
    assert!(chave.ends_with(".txt"));
    assert_eq!(le(&chave).await.expect("lê").as_deref(), Some("dia,valor\n1,2,50 é"));
    let (_, cabecalhos, _) = responde(serve(&chave, "a.csv").await.expect("serve")).await;
    assert_eq!(cabecalhos["content-disposition"], "attachment; filename=\"a.csv\"; filename*=UTF-8''a.csv");
    let foto = guarda(&mut png("a.png"), "extratos").await.expect("guarda");
    assert_eq!(le(&foto).await.expect("lê"), None);
    assert_eq!(le("extratos/00000000000000000000000000000000.txt").await.expect("lê"), None);
}

#[tokio::test]
async fn chave_de_fora_nao_chega_ao_disco() {
    let raiz = pasta();
    std::fs::create_dir_all(&raiz).expect("pasta");
    std::fs::write(raiz.join("segredo.txt"), "x").expect("grava");
    let hexa = "0123456789abcdef0123456789abcdef";
    for chave in [
        "",
        "segredo.txt",
        "/etc/passwd",
        "../segredo.txt",
        "fotos/../segredo.txt",
        &format!("../{hexa}.png"),
        &format!("fotos//{hexa}.png"),
        &format!("/fotos/{hexa}.png"),
        &format!("fotos/{hexa}.html"),
        &format!("fotos/{hexa}.png\0"),
        &format!("fotos/{}.png", hexa.to_uppercase()),
        &format!("fotos/{hexa}.png/x"),
        &format!("fotos\\{hexa}.png"),
    ] {
        assert!(!chave_valida(chave), "{chave:?}");
        assert_eq!(serve(chave, "x").await.expect("serve").status(), 404, "{chave:?}");
        assert_eq!(le(chave).await.expect("lê"), None);
        assert!(apaga(chave).await.is_err());
    }
    assert!(chave_valida(&format!("fotos/{hexa}.png")));
    for pasta in ["", "/", "a/", "/a", "a//b", "..", "a/../b", "Fotos", "fotos de 2026", "ação", "a.b"] {
        let e = guarda(&mut png("a.png"), pasta).await.expect_err(pasta);
        assert!(e.mensagem.contains("letras minúsculas"), "{e:?}");
    }
}

#[test]
fn nomes_de_download() {
    let tipo = |t: &str| TIPOS.iter().find(|x| x.tipo == t).expect("tipo");
    for (t, nome, esperado) in [
        ("image/jpeg", "foto.JPEG", "foto.JPEG"),
        ("image/jpeg", "foto", "foto.jpg"),
        ("text/plain", "pagina.html", "pagina.html.txt"),
        ("text/plain", "desenho.svg", "desenho.svg.txt"),
        ("application/zip", "planilha.xlsx", "planilha.xlsx"),
        ("application/octet-stream", "programa.exe", "programa.exe.bin"),
        ("image/png", "C:\\fotos\\a.png", "a.png"),
        ("image/png", "a\r\nSet-Cookie: x=1.png", "aSet-Cookie: x=1.png"),
        ("application/octet-stream", "foto\u{202E}gpj.exe", "fotogpj.exe.bin"),
        ("application/pdf", " .. ", "arquivo.pdf"),
        ("application/pdf", "", "arquivo.pdf"),
    ] {
        assert_eq!(nome_do_download(tipo(t), nome), esperado, "{nome:?}");
    }
    assert!(nome_do_download(tipo("image/png"), &"é".repeat(5000)).chars().count() < 160);
}

/// Todo tipo que o servidor detecta tem a extensão dele, sem repetir.
#[test]
fn os_tipos_sao_os_do_servidor() {
    let nossos: Vec<_> = TIPOS.iter().map(|t| t.tipo).collect();
    for (tipo, _) in titan_web::arquivo::TIPOS {
        assert!(nossos.contains(tipo), "{tipo}");
    }
    assert_eq!(nossos.len(), titan_web::arquivo::TIPOS.len());
    let mut extensoes: Vec<_> = TIPOS.iter().map(|t| t.extensao).collect();
    extensoes.sort_unstable();
    extensoes.dedup();
    assert_eq!(extensoes.len(), TIPOS.len());
    assert!(TIPOS.iter().all(|t| t.nomes.contains(&t.extensao)));
}

/// O arquivo guardado e o apagado acompanham o desfecho da requisição.
#[tokio::test]
async fn acompanha_a_requisicao() {
    use titan_web::ao_fim::escopo;
    let raiz = pasta();
    for deu_certo in [true, false] {
        let antigo = guarda(&mut png("a.png"), "perfis").await.expect("guarda");
        let (novo, pendentes) = escopo(async {
            let novo = guarda(&mut png("b.png"), "perfis").await.expect("guarda");
            apaga(&antigo).await.expect("apaga");
            // Dentro da requisição, os dois existem.
            assert!(raiz.join(&antigo).exists() && raiz.join(&novo).exists());
            novo
        })
        .await;
        pendentes.conclui(deu_certo).await;
        assert_eq!((raiz.join(&antigo).exists(), raiz.join(&novo).exists()), (!deu_certo, deu_certo));
    }
}

#[tokio::test]
async fn a_configuracao_do_destino() {
    let nada = |_: &str| None;
    assert_eq!(Destino::de_texto("disco:/dados/x", nada), Ok(Destino::Disco("/dados/x".into())));
    for texto in ["/dados/x", "disco:", "ftp://x", "s3:balde"] {
        let e = Destino::de_texto(texto, nada).expect_err(texto);
        assert!(e.starts_with("TITAN_ARQUIVOS"), "{e}");
    }
    // Uma pasta em que não dá para gravar: o caminho passa por um arquivo.
    let arquivo = std::env::temp_dir().join(format!("titan-arquivos-x-{}", std::process::id()));
    std::fs::write(&arquivo, "x").expect("grava");
    let e = disco::prepara(&arquivo.join("y")).await.expect_err("não é pasta");
    assert!(e.starts_with("TITAN_ARQUIVOS: não dá para gravar em"), "{e}");
    let _ = std::fs::remove_file(arquivo);
}

// ---- S3 ---------------------------------------------------------------------

type Pedidos = Arc<Mutex<Vec<(String, String, axum::http::HeaderMap, Vec<u8>)>>>;

/// Um S3 falso com um objeto por caminho; responde 503 às primeiras
/// `falhas`. A assinatura é conferida pelos vetores da AWS (`s3.rs`) e pelo
/// S3 de verdade de [`contra_um_s3_de_verdade`].
async fn s3_falso(falhas: usize) -> (Destino, Pedidos) {
    use axum::response::IntoResponse;
    let pedidos = Pedidos::default();
    let guardados = Arc::new(Mutex::new(std::collections::HashMap::<String, Vec<u8>>::new()));
    let restam = Arc::new(Mutex::new(falhas));
    let anota = Arc::clone(&pedidos);
    let atende = move |req: axum::extract::Request| {
        let (anota, guardados, restam) = (Arc::clone(&anota), Arc::clone(&guardados), Arc::clone(&restam));
        async move {
            let (partes, corpo) = req.into_parts();
            let corpo = axum::body::to_bytes(corpo, usize::MAX).await.expect("corpo").to_vec();
            let (metodo, caminho) = (partes.method.to_string(), partes.uri.path().to_string());
            anota.lock().expect("lock").push((metodo.clone(), caminho.clone(), partes.headers, corpo.clone()));
            let erro = |s: u16, codigo: &str| {
                let s = axum::http::StatusCode::from_u16(s).expect("status");
                (s, format!("<?xml version=\"1.0\"?><Error><Code>{codigo}</Code></Error>")).into_response()
            };
            {
                let mut restam = restam.lock().expect("lock");
                if *restam > 0 {
                    *restam -= 1;
                    return erro(503, "SlowDown");
                }
            }
            if !caminho.starts_with("/meu-balde/") {
                return erro(404, "NoSuchBucket");
            }
            let mut guardados = guardados.lock().expect("lock");
            match metodo.as_str() {
                "PUT" => {
                    guardados.insert(caminho, corpo);
                    ().into_response()
                }
                "GET" => match guardados.get(&caminho) {
                    Some(b) => b.clone().into_response(),
                    None => erro(404, "NoSuchKey"),
                },
                _ => {
                    guardados.remove(&caminho);
                    axum::http::StatusCode::NO_CONTENT.into_response()
                }
            }
        }
    };
    let porta = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("porta");
    let endereco = porta.local_addr().expect("endereço");
    tokio::spawn(async move { axum::serve(porta, axum::Router::new().fallback(atende)).await });
    let texto = format!("s3://meu-balde?endpoint=http://{endereco}&prefixo=app");
    (Destino::de_texto(&texto, |n| Some(format!("v-{n}"))).expect("destino"), pedidos)
}

/// Grava, lê, apaga e lê de novo.
async fn roteiro(destino: &Destino) {
    let chave = chave_nova("fotos", "image/png").expect("chave");
    destino.grava(&chave, &png("a.png")).await.expect("grava");
    let (corpo, tamanho) = destino.abre(&chave).await.expect("abre").expect("existe");
    let lido = axum::body::to_bytes(corpo, usize::MAX).await.expect("corpo");
    assert_eq!((&lido[..], tamanho), (PNG, PNG.len() as u64));
    destino.apaga(&chave).await.expect("apaga");
    assert!(destino.abre(&chave).await.expect("abre").is_none());
    destino.apaga(&chave).await.expect("o que não existe não é erro");
}

#[tokio::test]
async fn s3_com_o_servidor_falso() {
    let (destino, pedidos) = s3_falso(0).await;
    let Destino::S3(balde) = &destino else { unreachable!() };
    balde.confere().await.expect("confere");
    roteiro(&destino).await;
    let pedidos = pedidos.lock().expect("lock");
    let (metodo, caminho, cabecalhos, corpo) = &pedidos[2];
    assert!(metodo == "PUT" && caminho.starts_with("/meu-balde/app/fotos/") && corpo == PNG);
    assert_eq!((&cabecalhos["content-type"], &cabecalhos["content-length"]), (&"image/png".parse().unwrap(), &"16".parse().unwrap()));
    let autorizacao = cabecalhos["authorization"].to_str().expect("texto");
    assert!(
        autorizacao.contains("SignedHeaders=content-type;host;x-amz-content-sha256;x-amz-date,"),
        "{autorizacao}"
    );
}

#[tokio::test]
async fn s3_tenta_de_novo_e_desiste() {
    let (destino, pedidos) = s3_falso(2).await;
    roteiro(&destino).await;
    assert_eq!(pedidos.lock().expect("lock").iter().filter(|p| p.0 == "PUT" && p.3 == PNG).count(), 3);

    let (destino, _) = s3_falso(3).await;
    let e = destino.abre("fotos/x.png").await.expect_err("desiste");
    assert!(e.ends_with("503 SlowDown"), "{e}");

    // Um balde que não existe é erro ao subir, sem insistir.
    let (destino, pedidos) = s3_falso(0).await;
    let Destino::S3(balde) = &destino else { unreachable!() };
    let texto = format!("s3://outro-balde?endpoint={}", balde.endpoint());
    let Ok(Destino::S3(outro)) = Destino::de_texto(&texto, |_| Some("x".to_string())) else { unreachable!() };
    let e = outro.confere().await.expect_err("não existe");
    assert!(e.contains("o balde 'outro-balde' não aceita arquivos") && e.ends_with("404 NoSuchBucket"), "{e}");
    assert_eq!(pedidos.lock().expect("lock").len(), 1);
}

/// Contra um S3 de verdade (o Silo da homologação), só com
/// `TITAN_TESTE_S3=s3://balde?endpoint=...` e a chave em `TITAN_S3_CHAVE` e
/// `TITAN_S3_SEGREDO`. Use um balde próprio.
#[tokio::test]
async fn contra_um_s3_de_verdade() {
    let Ok(texto) = std::env::var("TITAN_TESTE_S3") else {
        eprintln!("sem TITAN_TESTE_S3: o teste contra um S3 de verdade foi pulado");
        return;
    };
    let destino = Destino::de_texto(&texto, |n| std::env::var(n).ok()).expect("destino");
    let Destino::S3(balde) = &destino else { panic!("TITAN_TESTE_S3 precisa ser s3://") };
    balde.confere().await.expect("confere");
    roteiro(&destino).await;
    // Um arquivo de vários pedaços.
    let grande: Vec<u8> = PNG.iter().copied().chain((0..3_000_000u32).map(|i| i as u8)).collect();
    let chave = chave_nova("fotos", "image/png").expect("chave");
    destino.grava(&chave, &Arquivo::de_bytes("g.png", &grande).expect("arquivo")).await.expect("grava");
    let (corpo, _) = destino.abre(&chave).await.expect("abre").expect("existe");
    let lido = axum::body::to_bytes(corpo, usize::MAX).await.expect("corpo");
    assert!(lido == grande);
    destino.apaga(&chave).await.expect("apaga");
    // A chave errada é recusada, e o segredo não aparece no erro.
    let errado = Destino::de_texto(&texto, |n| Some(if n == "TITAN_S3_SEGREDO" { "segredo-errado".into() } else { std::env::var(n).ok()? }));
    let Ok(Destino::S3(errado)) = errado else { unreachable!() };
    let e = errado.confere().await.expect_err("assinatura errada");
    assert!(e.contains("403") && !e.contains("segredo-errado"), "{e}");
}
