//! T143: o exemplo `examples/web/loja`, construído pela CLI e conferido por
//! HTTP: as duas telas (a página e o envelope), a ilha no detalhe, o 404, a
//! página SSR sem JavaScript, a API, o CSS com escopo e o `publico/`.
//!
//! T156: o catálogo é um `modelo`, num SQLite: o binário aplica a migração
//! e planta as sementes antes de subir.
//!
//! T168: as avaliações (a segunda migração e duas sementes) e a página SSR
//! do formulário, com o `formulario.js` só nela.
//!
//! T186: as contas, a administração e as fotos: a loja sobe com o que elas
//! pedem do ambiente, e quem não entrou vai para `/entrar`. O roteiro de
//! quem entra é do Playwright (`contas.spec.mjs` e `admin.spec.mjs`).
//!
//! O exemplo é copiado para um diretório temporário: o teste não deixa
//! `build/` nem binário dentro do repositório. O navegador de verdade fica
//! com a T144 (Playwright, na homologação).

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

fn copia(origem: &Path, destino: &Path) {
    std::fs::create_dir_all(destino).expect("cria");
    for entrada in std::fs::read_dir(origem).expect("lê o exemplo").flatten() {
        let nome = entrada.file_name();
        if nome == "build" || nome == "loja" || nome.to_string_lossy().starts_with("loja.db") {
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

struct Servidor(Child);

impl Drop for Servidor {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// `(status, cabeçalhos em minúsculas, corpo)` de um GET.
fn get(endereco: &str, caminho: &str, cabecalhos: &[&str]) -> (u16, String, String) {
    let mut c = std::net::TcpStream::connect(endereco).expect("conecta");
    let mut pedido = format!("GET {caminho} HTTP/1.1\r\nhost: x\r\nconnection: close\r\n");
    for h in cabecalhos {
        pedido.push_str(h);
        pedido.push_str("\r\n");
    }
    pedido.push_str("\r\n");
    c.write_all(pedido.as_bytes()).expect("envia");
    let mut resposta = String::new();
    c.read_to_string(&mut resposta).expect("lê");
    let (cabeca, corpo) = resposta.split_once("\r\n\r\n").expect("resposta HTTP");
    let status = cabeca.split(' ').nth(1).and_then(|s| s.parse().ok()).expect("status");
    (status, cabeca.to_ascii_lowercase(), corpo.to_string())
}

/// T189: os testes da própria loja, com o banco, as telas, o envio da foto,
/// a fila e os e-mails, cada um num processo.
#[test]
fn os_testes_da_loja_passam() {
    let dir: PathBuf = std::env::temp_dir().join(format!("titan-testes-loja-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copia(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/web/loja"), &dir);
    let saida = Command::new(env!("CARGO_BIN_EXE_titan"))
        .arg("testar")
        .current_dir(&dir)
        .env("TITAN_TARGET_DIR", Path::new(env!("CARGO_TARGET_TMPDIR")).join("titan-alvo"))
        // O banco e a caixa de e-mail de quem chama não chegam aos testes.
        .env("TITAN_BANCO_URL", "postgres://ninguem@127.0.0.1:1/nada")
        .env("TITAN_SMTP_URL", "smtp://127.0.0.1:1?tls=nao")
        .output()
        .expect("titan testar");
    let texto = String::from_utf8_lossy(&saida.stdout);
    assert!(saida.status.success(), "{texto}\n{}", String::from_utf8_lossy(&saida.stderr));
    assert!(texto.contains("\n12 testes passaram em "), "{texto}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn exemplo_loja_telas_ilha_ssr_e_api() {
    let dir: PathBuf = std::env::temp_dir().join(format!("titan-exemplo-loja-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copia(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/web/loja"), &dir);

    let construir = Command::new(env!("CARGO_BIN_EXE_titan"))
        .arg("construir")
        .arg(&dir)
        .env("TITAN_TARGET_DIR", Path::new(env!("CARGO_TARGET_TMPDIR")).join("titan-alvo"))
        .output()
        .expect("titan construir");
    assert!(construir.status.success(), "{}", String::from_utf8_lossy(&construir.stderr));
    // Os modelos batem com a migração do exemplo: sem aviso.
    assert!(!String::from_utf8_lossy(&construir.stderr).contains("aviso"), "{}", String::from_utf8_lossy(&construir.stderr));

    // O banco: a migração e as sementes (de novo, sem duplicar).
    let banco = format!("sqlite:{}", dir.join("loja.db").display());
    let ambiente = [
        ("TITAN_BANCO_URL", banco.clone()),
        ("TITAN_ARQUIVOS", format!("disco:{}", dir.join("arquivos").display())),
        ("TITAN_SMTP_URL", "log:".to_string()),
        ("TITAN_SEGREDO", "o segredo da loja do teste, com mais de 32".to_string()),
    ];
    // A migração só precisa do banco.
    let loja = |args: &[&str]| {
        let quantas = if args[0] == "migracao" { 1 } else { ambiente.len() };
        let saida = Command::new(dir.join("loja")).args(args).envs(ambiente[..quantas].iter().cloned()).output().expect("./loja");
        (saida.status.code(), String::from_utf8_lossy(&saida.stdout).into_owned(), String::from_utf8_lossy(&saida.stderr).into_owned())
    };
    assert_eq!(
        loja(&["migracao", "aplicar"]),
        (Some(0), "aplicada: 0001_inicial\naplicada: 0002_avaliacoes\naplicada: 0003_contas\naplicada: 0004_fotos\n\
             criada: a fila de tarefas (titan_tarefas e titan_agenda)\n"
                .to_string(), String::new())
    );
    assert_eq!(loja(&["semear"]), (Some(0), "sementes plantadas.\n".to_string(), String::new()));
    assert_eq!(loja(&["semear"]), (Some(0), "sementes plantadas.\n".to_string(), String::new()));

    let mut filho = Command::new(dir.join("loja"))
        .env("TITAN_ENDERECO", "127.0.0.1:0")
        .envs(ambiente.iter().cloned())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("sobe o exemplo");
    let mut linha = String::new();
    BufReader::new(filho.stdout.take().expect("stdout")).read_line(&mut linha).expect("linha");
    let endereco = linha.trim().strip_prefix("Titan Web ouvindo em http://").expect("endereço").to_string();
    let _s = Servidor(filho);
    let e = endereco.as_str();
    const PROPS: &str = "accept: application/vnd.titan.props+json";

    // A lista: uma tela, com a moldura (filhos), os cartões e o preço.
    let (st, cab, inicio) = get(e, "/", &[]);
    assert_eq!(st, 200);
    assert!(cab.contains("content-security-policy: default-src 'self'; script-src 'self' 'sha256-"), "{cab}");
    for trecho in [
        "<title>Produtos · Loja Titan</title>",
        "<script type=\"importmap\">",
        "<script type=\"application/json\" id=\"titan-tela\">{\"modulo\":\"telas.js\",\"componente\":\"Inicio\"",
        "6 produtos no catálogo.",
        "<a href=\"/p/1\" class=\"t-",
        ">R$ 32,90</strong>",
        ">R$ 7,05</strong>",
        ">R$ 3,90</strong>",
        "<a class=\"ver t-",
    ] {
        assert!(inicio.contains(trecho), "faltou {trecho}:\n{inicio}");
    }
    let (st, cab, envelope) = get(e, "/", &[PROPS]);
    assert_eq!(st, 200);
    assert!(cab.contains("content-type: application/vnd.titan.props+json"), "{cab}");
    assert!(envelope.starts_with("{\"modulo\":\"telas.js\",\"componente\":\"Inicio\",\"props\":{\"aviso\":\"\",\"produtos\":[{"), "{envelope}");
    assert!(envelope.ends_with("\"total\":6}}"), "{envelope}");

    // O detalhe: a outra tela, com a ilha e os relacionados.
    let (st, _, detalhe) = get(e, "/p/4", &[]);
    assert_eq!(st, 200);
    for trecho in [
        "<title>Coador de pano · Loja Titan</title>",
        "<titan-ilha data-titan-raiz=\"\" modulo=\"carrinho.js\" componente=\"Comprar\" carregar=\"visivel\" data-props=\"{&quot;produto&quot;:4}\">",
        "data-t-click=\"adiciona\">Adicionar ao carrinho</button>",
        "<script type=\"module\" src=\"/_titan/titan/ilha.js\"></script>",
        "Da mesma categoria",
        "<a href=\"/p/3\" class=\"t-",
    ] {
        assert!(detalhe.contains(trecho), "faltou {trecho}:\n{detalhe}");
    }
    let (_, _, props) = get(e, "/p/4", &[PROPS]);
    assert!(props.contains("\"relacionados\":[{\"categoria\":\"Casa\",\"centavos\":5900"), "{props}");
    assert_eq!(get(e, "/p/99", &[]).0, 404);
    assert_eq!(get(e, "/p/99", &[PROPS]).0, 404);

    // A página SSR: a moldura e o CSS, nenhum módulo; o runtime de uma tela
    // que pede props a ela recebe 204 e recarrega.
    let (st, _, sobre) = get(e, "/sobre", &[]);
    assert_eq!(st, 200);
    assert!(sobre.contains("<h1 class=\"t-") && sobre.contains("Versão 0.1."), "{sobre}");
    assert!(sobre.contains("<link rel=\"stylesheet\" href=\"/_titan/estilo."), "{sobre}");
    assert!(!sobre.contains("type=\"module\"") && !sobre.contains("titan-tela"), "{sobre}");
    assert_eq!(get(e, "/sobre", &[PROPS]).0, 204);

    // T168: as avaliações no detalhe, e o formulário numa página SSR, a
    // única que carrega o `formulario.js`.
    let (_, _, caderno) = get(e, "/p/5", &[]);
    for trecho in [
        "Nota 4,5 de 5 (2 avaliações)</p>",
        "<strong class=\"t-",
        "role=\"img\" aria-label=\"nota 5 de 5\">★★★★★</span>",
        "O papel aguenta caneta-tinteiro.",
        "<a href=\"/p/5/avaliar\" class=\"t-",
    ] {
        assert!(caderno.contains(trecho), "faltou {trecho}:\n{caderno}");
    }
    // O importmap lista o `formulario.js`, mas a página sem formulário não
    // o carrega.
    assert!(!caderno.contains("src=\"/_titan/titan/formulario."), "{caderno}");
    let (st, _, avaliar) = get(e, "/p/5/avaliar", &[]);
    assert_eq!(st, 200);
    for trecho in [
        "<script type=\"module\" src=\"/_titan/titan/formulario.",
        "action=\"/p/5/avaliar\" method=\"post\" data-titan-form=\"avaliacoes:NovaAvaliacao\"><input type=\"hidden\" \
         name=\"_csrf\"",
        "type=\"text\" required minlength=\"1\" maxlength=\"40\">",
        "type=\"number\" required min=\"1\" max=\"5\">",
        // O comentário pode ir vazio: sem `required`.
        "<textarea id=\"comentario\" name=\"comentario\" rows=\"4\" class=\"t-",
        "maxlength=\"500\"></textarea><span class=\"titan-erro t-",
    ] {
        assert!(avaliar.contains(trecho), "faltou {trecho}:\n{avaliar}");
    }
    assert!(!avaliar.contains("comentario\" rows=\"4\" class=\"t-srlslfg\" required"), "{avaliar}");
    assert_eq!(get(e, "/p/99/avaliar", &[]).0, 404);
    assert_eq!(get(e, "/p/5/avaliar", &[PROPS]).0, 204);

    // T166: o erro, para quem pede HTML, é a página da loja, na moldura e
    // com o CSS; a API e quem pede JSON ficam como antes.
    const HTML: &str = "accept: text/html,application/xhtml+xml,*/*;q=0.8";
    for caminho in ["/nao-existe", "/p/99", "/p/99/avaliar"] {
        let (st, cab, pagina) = get(e, caminho, &[HTML]);
        assert_eq!(st, 404, "{caminho}");
        assert!(cab.contains("content-type: text/html; charset=utf-8"), "{caminho}: {cab}");
        for trecho in [
            "<title>Página não encontrada · Loja Titan</title>",
            "<link rel=\"stylesheet\" href=\"/_titan/",
            "Erro 404</p>",
            ">O endereço que você abriu não existe nesta loja.</p>",
            "href=\"/\">Ver os produtos</a>",
        ] {
            assert!(pagina.contains(trecho), "{caminho}: faltou {trecho}:\n{pagina}");
        }
        assert!(!pagina.contains("<script type=\"module\""), "{caminho}: {pagina}");
    }
    let (st, cab, _) = get(e, "/nao-existe", &[]);
    assert_eq!(st, 404);
    assert!(!cab.contains("text/html"), "{cab}");
    let (st, cab, _) = get(e, "/api/nao-existe", &[HTML]);
    assert_eq!(st, 404);
    assert!(!cab.contains("text/html"), "{cab}");

    // A API, o CSS com escopo e o `publico/`.
    let (st, _, api) = get(e, "/api/produtos", &[]);
    assert_eq!(st, 200);
    assert_eq!(api.matches("\"id\":").count(), 6, "{api}");
    let inicio_css = inicio.find("<link rel=\"stylesheet\" href=\"").expect("link") + 29;
    let css_url = &inicio[inicio_css..inicio_css + inicio[inicio_css..].find('"').expect("fim")];
    let (st, cab, css) = get(e, css_url, &[]);
    assert_eq!(st, 200);
    assert!(cab.contains("content-type: text/css") && cab.contains("immutable"), "{cab}");
    // Duas `.grade` (a da lista e a do detalhe), cada uma com a sua classe.
    assert_eq!(css.matches(".grade.t-").count(), 2, "{css}");
    let (st, cab, svg) = get(e, "/publico/logo.svg", &[]);
    assert_eq!(st, 200);
    assert!(cab.contains("content-type: image/svg+xml") && svg.starts_with("<svg"), "{cab}");

    // As contas, a administração e a foto: quem não entrou vai para a
    // entrada, com a volta; um produto sem foto não tem `<img>` nem arquivo.
    for (caminho, volta) in [("/conta", "%2Fconta"), ("/admin", "%2Fadmin"), ("/fotos/1/trocar", "%2Ffotos%2F1%2Ftrocar")] {
        let (st, cab, _) = get(e, caminho, &[HTML]);
        assert_eq!(st, 303, "{caminho}: {cab}");
        assert!(cab.contains(&format!("location: /entrar?volta={}", volta.to_ascii_lowercase())), "{cab}");
    }
    let (st, _, entrar) = get(e, "/entrar?volta=//fora.exemplo", &[]);
    assert_eq!(st, 200);
    assert!(entrar.contains("<title>Entrar · Loja Titan</title>"), "{entrar}");
    // Um endereço de fora não vira a volta.
    let volta = &entrar[entrar.find("name=\"volta\"").expect("a volta")..];
    assert!(volta[..volta.find('>').expect("fim")].contains("value=\"/\""), "{volta}");
    assert_eq!(get(e, "/fotos/1", &[]).0, 404);
    assert!(!detalhe.contains("/fotos/4"), "{detalhe}");

    let _ = std::fs::remove_dir_all(&dir);
}
