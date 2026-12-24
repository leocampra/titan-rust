//! T173: `titan gerar autenticacao` num projeto novo, construído e servido
//! de verdade (SQLite). O teste é um navegador mínimo: guarda o cookie,
//! lê o `_csrf` e o `_volta` da tela e manda o formulário, como o curl
//! faria. Confere o cadastro, a entrada com a volta, o e-mail repetido, a
//! senha errada, a saída, a troca de senha, o "sair de todos" e o limite de
//! tentativas; a confirmação do e-mail e o "esqueci a senha" (T181), com os
//! links tirados dos e-mails que a fila escreve no log; e a autorização (T174): a rota com `contas.exige_admin`, o
//! administrador que sai das sementes por `contas.concede`.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

fn titan() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_titan"));
    c.env(
        "TITAN_TARGET_DIR",
        Path::new(env!("CARGO_TARGET_TMPDIR")).join("titan-alvo"),
    );
    c
}

struct Servidor(Child);

impl Drop for Servidor {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Resposta {
    status: u16,
    cabeca: String,
    corpo: String,
}

impl Resposta {
    /// O valor do cabeçalho `nome` (o nome em minúsculas).
    fn cabecalho(&self, nome: &str) -> Option<&str> {
        self.cabeca.lines().find_map(|l| {
            let (n, v) = l.split_once(": ")?;
            n.eq_ignore_ascii_case(nome).then_some(v)
        })
    }

    fn local(&self) -> Option<&str> {
        self.cabecalho("location")
    }
}

/// Um aparelho: o cookie da sessão, que cada resposta pode trocar.
struct Aparelho<'a> {
    endereco: &'a str,
    cookie: Option<String>,
    aceita_html: bool,
}

impl<'a> Aparelho<'a> {
    fn novo(endereco: &'a str) -> Self {
        Aparelho { endereco, cookie: None, aceita_html: false }
    }

    fn pede(&mut self, metodo: &str, caminho: &str, corpo: &str) -> Resposta {
        let mut c = std::net::TcpStream::connect(self.endereco).expect("conecta");
        let mut pedido = format!(
            "{metodo} {caminho} HTTP/1.1\r\nhost: {e}\r\norigin: http://{e}\r\nconnection: close\r\n",
            e = self.endereco
        );
        if let Some(cookie) = &self.cookie {
            pedido.push_str(&format!("cookie: {cookie}\r\n"));
        }
        if self.aceita_html {
            pedido.push_str("accept: text/html\r\n");
        }
        if metodo == "POST" {
            pedido.push_str(&format!(
                "content-type: application/x-www-form-urlencoded\r\ncontent-length: {}\r\n",
                corpo.len()
            ));
        }
        pedido.push_str("\r\n");
        pedido.push_str(corpo);
        c.write_all(pedido.as_bytes()).expect("envia");
        let mut resposta = String::new();
        c.read_to_string(&mut resposta).expect("lê");
        let (cabeca, corpo) = resposta.split_once("\r\n\r\n").expect("resposta HTTP");
        let status = cabeca.split(' ').nth(1).and_then(|s| s.parse().ok()).expect("status");
        let r = Resposta { status, cabeca: cabeca.to_string(), corpo: corpo.to_string() };
        if let Some(cookie) = r.cabecalho("set-cookie") {
            self.cookie = Some(cookie.split(';').next().expect("o par do cookie").to_string());
        }
        r
    }

    fn get(&mut self, caminho: &str) -> Resposta {
        self.pede("GET", caminho, "")
    }

    /// Um GET como o do navegador (`Accept: text/html`), que recebe a
    /// página de erro.
    fn pede_html(&mut self, caminho: &str) -> Resposta {
        self.aceita_html = true;
        let r = self.pede("GET", caminho, "");
        self.aceita_html = false;
        r
    }

    /// Abre `tela`, lê o `_csrf` e o `_volta` do formulário que manda para
    /// `acao` e o envia com `campos`.
    fn envia(&mut self, tela: &str, acao: &str, campos: &str) -> Resposta {
        let pagina = self.get(tela).corpo;
        let form = pagina
            .split("<form")
            .find(|f| f.contains(&format!("action=\"{acao}\"")))
            .unwrap_or_else(|| panic!("o formulário de {acao} em {tela}: {pagina}"));
        let oculto = |nome: &str| {
            let marca = format!("name=\"{nome}\" value=\"");
            let inicio = form.find(&marca).unwrap_or_else(|| panic!("{nome} em {acao}")) + marca.len();
            form[inicio..].split('"').next().expect("valor").to_string()
        };
        let corpo = format!("_csrf={}&_volta={}&{campos}", oculto("_csrf"), oculto("_volta"));
        self.pede("POST", acao, &corpo)
    }

    /// A mensagem do `<span>` de erro do campo na tela.
    fn erro(&mut self, tela: &str, campo: &str) -> String {
        let pagina = self.get(tela).corpo;
        let marca = format!("id=\"titan-erro-{campo}\" role=\"alert\">");
        let inicio = pagina.find(&marca).unwrap_or_else(|| panic!("o erro de {campo}: {pagina}")) + marca.len();
        pagina[inicio..].split('<').next().expect("mensagem").to_string()
    }
}

/// O log do servidor, lido enquanto ele roda: os e-mails saem nele.
#[derive(Clone, Default)]
struct Log(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

impl Log {
    fn le(&self, saida: impl Read + Send + 'static) {
        let linhas = self.0.clone();
        std::thread::spawn(move || {
            for linha in BufReader::new(saida).lines().map_while(Result::ok) {
                linhas.lock().expect("log").push(linha);
            }
        });
    }

    fn quantos(&self, assunto: &str) -> usize {
        let marca = format!("\"assunto\":\"{assunto}\"");
        self.0.lock().expect("log").iter().filter(|l| l.contains(&marca)).count()
    }

    /// O `n`-ésimo e-mail com o assunto, esperando a fila.
    fn email(&self, assunto: &str, n: usize) -> String {
        let marca = format!("\"assunto\":\"{assunto}\"");
        for _ in 0..500 {
            if let Some(l) = self.0.lock().expect("log").iter().filter(|l| l.contains(&marca)).nth(n - 1) {
                return l.clone();
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("não veio o e-mail {n} '{assunto}': {:#?}", self.0.lock().expect("log"));
    }
}

/// O caminho do link que o e-mail traz, que começa no endereço do site.
fn link(email: &str, endereco: &str) -> String {
    let base = format!("http://{endereco}");
    let inicio = email.find(&base).unwrap_or_else(|| panic!("o link em {email}")) + base.len();
    email[inicio..].split(['\\', '"', ' ']).next().expect("link").to_string()
}

#[test]
fn gerar_autenticacao_num_projeto_novo() {
    let base: PathBuf = std::env::temp_dir().join(format!("titan-cli-autenticacao-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("cria");
    assert!(titan().args(["novo", "site"]).current_dir(&base).status().expect("novo").success());
    let dir = base.join("site");

    // O gerador: os arquivos, o módulo, o import, as rotas e a migração.
    let saida = titan().args(["gerar", "autenticacao"]).current_dir(&dir).output().expect("gerar");
    let texto = String::from_utf8_lossy(&saida.stdout);
    assert!(saida.status.success(), "{}", String::from_utf8_lossy(&saida.stderr));
    assert!(texto.contains("criada: migracoes/0001_contas.toml"), "{texto}");
    assert!(
        texto.contains("+ tabela usuario (id, nome, email, email_confirmado, senha_resumo, versao_da_sessao, criado_em)"),
        "{texto}"
    );
    for arquivo in [
        "src/contas.titan",
        "src/contas_moldura.html",
        "src/contas_entrar.html",
        "src/contas_cadastrar.html",
        "src/contas_conta.html",
        "src/contas_esqueci.html",
        "src/contas_redefinir.html",
        "src/contas_confirmar.html",
        "src/contas.css",
        "testes/contas.titan",
    ] {
        assert!(dir.join(arquivo).is_file(), "falta {arquivo}");
    }
    let toml = std::fs::read_to_string(dir.join("titan.toml")).expect("toml");
    assert!(toml.contains("\ncontas = \"src/contas.titan\"\n"), "{toml}");
    let app = std::fs::read_to_string(dir.join("src/app.titan")).expect("app");
    assert!(app.contains("import saudacoes\nimport contas\n"), "{app}");
    assert!(app.contains("    usuario -> contas.atual\n"), "{app}");

    // De novo: recusa, sem tocar em nada.
    let repetido = titan().args(["gerar", "autenticacao"]).current_dir(&dir).output().expect("gerar");
    assert!(!repetido.status.success());
    assert!(
        String::from_utf8_lossy(&repetido.stderr).contains("já declara `usuario -> f`"),
        "{}",
        String::from_utf8_lossy(&repetido.stderr)
    );
    assert_eq!(std::fs::read_to_string(dir.join("src/app.titan")).expect("app"), app);
    let errado = titan().args(["gerar", "painel"]).current_dir(&dir).output().expect("gerar");
    assert!(String::from_utf8_lossy(&errado.stderr).contains("não sei gerar 'painel'"));

    // T189: os testes que vêm com as contas passam sem mudar nada.
    let testes = titan().args(["testar", "contas"]).current_dir(&dir).output().expect("testar");
    let texto = String::from_utf8_lossy(&testes.stdout);
    assert!(
        testes.status.success() && texto.contains("\n7 testes passaram em "),
        "{texto}\n{}",
        String::from_utf8_lossy(&testes.stderr)
    );

    // E falham quando se quebra o que eles conferem: sem olhar a versão da
    // sessão, a troca de senha não tira os outros aparelhos.
    let caminho = dir.join("src/contas.titan");
    let certo = std::fs::read_to_string(&caminho).expect("contas");
    let quebrado = certo.replacen("u ~= nil and u.versao_da_sessao == sessao.versao()", "u ~= nil", 1);
    assert_ne!(certo, quebrado);
    std::fs::write(&caminho, quebrado).expect("escreve");
    let testes = titan().args(["testar", "contas"]).current_dir(&dir).output().expect("testar");
    let texto = String::from_utf8_lossy(&testes.stdout);
    assert!(!testes.status.success() && texto.contains("\n1 de 7 falhou em "), "{texto}");
    assert!(texto.contains("FALHOU  contas.trocar_a_senha_tira_os_outros_aparelhos ("), "{texto}");
    std::fs::write(&caminho, certo).expect("escreve");

    // A autorização (T174): uma rota de administração e as sementes que
    // fazem da Ana a administradora.
    std::fs::write(dir.join("src/app.titan"), format!(
        "{app}\nfunction painel(u: contas.Usuario): string\n    return \"<h1>Painel</h1>\"\nend\n\n\
         rotas web\n    grupo \"/admin\" com contas.exige_admin\n        get \"/\" -> painel\n    end\n    \
         admin \"/gestao\" -> contas.e_admin\nend\n"
    ))
    .expect("app");
    std::fs::write(
        dir.join("src/sementes.titan"),
        "import contas\n\nfunction semear()\n    local u? = contas.Usuario.onde(email == \"ana@x.com\").primeiro()\n    \
         if u ~= nil then\n        contas.concede(u, \"administradores\", contas.AdministrarContas)\n    end\nend\n",
    )
    .expect("sementes");
    std::fs::write(dir.join("titan.toml"), format!("{toml}\n[web]\nsementes = \"src/sementes.titan\"\n")).expect("toml");

    let rotas = titan().arg("rotas").current_dir(&dir).output().expect("rotas");
    let rotas = String::from_utf8_lossy(&rotas.stdout);
    // A largura da coluna é a do maior caminho, que muda com o programa.
    assert!(rotas.lines().any(|l| l.split_whitespace().eq(["POST", "/conta/sair-de-todos", "contas.sai_de_todos", "[escreve]"])), "{rotas}");

    // Construído, com a migração aplicada num SQLite.
    let construir = titan().arg("construir").current_dir(&dir).output().expect("construir");
    assert!(construir.status.success(), "{}", String::from_utf8_lossy(&construir.stderr));
    let banco = format!("sqlite://{}?mode=rwc", dir.join("dados.db").display());
    let segredo = "segredo-de-teste-com-mais-de-32-caracteres";
    let aplicar = Command::new(dir.join("site"))
        .args(["migracao", "aplicar"])
        .env("TITAN_BANCO_URL", &banco)
        .output()
        .expect("migracao aplicar");
    assert!(aplicar.status.success(), "{}", String::from_utf8_lossy(&aplicar.stderr));
    let mut filho = Command::new(dir.join("site"))
        .env("TITAN_ENDERECO", "127.0.0.1:0")
        .env("TITAN_BANCO_URL", &banco)
        .env("TITAN_SEGREDO", segredo)
        .env("TITAN_SMTP_URL", "log:")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("sobe o site");
    let log = Log::default();
    log.le(filho.stderr.take().expect("stderr"));
    let mut linha = String::new();
    BufReader::new(filho.stdout.take().expect("stdout")).read_line(&mut linha).expect("linha");
    let _servidor = Servidor(filho);
    let endereco = linha
        .trim()
        .strip_prefix("Titan Web ouvindo em http://")
        .expect("endereço")
        .to_string();
    let e = endereco.as_str();

    // Sem login, a conta manda para /entrar com a volta.
    let mut ana = Aparelho::novo(e);
    let r = ana.get("/conta");
    assert_eq!((r.status, r.local()), (303, Some("/entrar?volta=%2Fconta")));
    assert!(ana.get("/entrar?volta=%2Fconta").corpo.contains("name=\"volta\" type=\"hidden\""));
    assert!(ana.get("/entrar?volta=%2F%2Fmal.exemplo").corpo.contains("value=\"/\""));

    // O cadastro: a regra da senha, e depois a conta criada e já dentro.
    let r = ana.envia("/cadastrar", "/cadastrar", "nome=Ana&email=ana%40x.com&senha=curta");
    assert_eq!((r.status, r.local()), (303, Some("/cadastrar")));
    assert_eq!(ana.erro("/cadastrar", "senha"), "deve ter entre 12 e 128 caracteres");
    // Das mais usadas nos vazamentos (`senha.comum`), aqui e nas duas trocas.
    let muito_usada = "esta senha é muito usada; escolha outra";
    ana.envia("/cadastrar", "/cadastrar", "nome=Ana&email=ana%40x.com&senha=Qwerty123456");
    assert_eq!(ana.erro("/cadastrar", "senha"), muito_usada);
    let r = ana.envia("/cadastrar", "/cadastrar", "nome=Ana&email=Ana%40X.com&senha=senha-bem-longa-1");
    assert_eq!((r.status, r.local()), (303, Some("/")));
    let conta = ana.get("/conta");
    assert_eq!(conta.status, 200);
    assert!(conta.corpo.contains("Conta criada. Olá, Ana."), "{}", conta.corpo);
    assert!(conta.corpo.contains("Ana &lt;ana@x.com&gt;"), "o e-mail em minúsculas: {}", conta.corpo);
    assert!(!conta.corpo.contains("argon2"), "o resumo da senha é privado");

    // O mesmo e-mail, de outro aparelho.
    let mut outra = Aparelho::novo(e);
    let r = outra.envia("/cadastrar", "/cadastrar", "nome=Outra&email=ANA%40x.com&senha=senha-bem-longa-2");
    assert_eq!(r.local(), Some("/cadastrar"));
    assert_eq!(outra.erro("/cadastrar", "email"), "já existe uma conta com este e-mail");

    // Sair, e a senha errada: a mesma mensagem para quem tem e quem não tem conta.
    let r = ana.envia("/conta", "/sair", "");
    assert_eq!((r.status, r.local()), (303, Some("/")));
    assert_eq!(ana.get("/conta").status, 303);
    ana.envia("/entrar", "/entrar", "email=ana%40x.com&senha=errada&volta=%2Fconta");
    assert_eq!(ana.erro("/entrar", "senha"), "e-mail ou senha incorretos");
    ana.envia("/entrar", "/entrar", "email=ninguem%40x.com&senha=errada");
    assert_eq!(ana.erro("/entrar", "senha"), "e-mail ou senha incorretos");

    // Entrar volta para onde estava; um destino de fora vira "/".
    let r = ana.envia("/entrar", "/entrar", "email=ANA%40x.com&senha=senha-bem-longa-1&volta=%2Fconta");
    assert_eq!((r.status, r.local()), (303, Some("/conta")));
    assert!(ana.get("/conta").corpo.contains("Olá, Ana."));
    let mut celular = Aparelho::novo(e);
    let r = celular.envia(
        "/entrar",
        "/entrar",
        "email=ana%40x.com&senha=senha-bem-longa-1&lembrar=true&volta=https%3A%2F%2Fmal.exemplo",
    );
    assert_eq!((r.status, r.local()), (303, Some("/")));
    assert!(r.cabeca.contains("Max-Age=2592000"), "lembrar dura 30 dias: {}", r.cabeca);
    assert_eq!(celular.get("/conta").status, 200);

    // Trocar a senha tira o celular; este aparelho continua dentro.
    ana.envia("/conta", "/conta/senha", "atual=errada&nova=outra-senha-longa");
    assert_eq!(ana.erro("/conta", "atual"), "a senha atual não confere");
    ana.envia("/conta", "/conta/senha", "atual=senha-bem-longa-1&nova=123456789012");
    assert_eq!(ana.erro("/conta", "nova"), muito_usada);
    let r = ana.envia("/conta", "/conta/senha", "atual=senha-bem-longa-1&nova=outra-senha-longa");
    assert_eq!(r.local(), Some("/conta"));
    assert!(ana.get("/conta").corpo.contains("Senha trocada."));
    assert_eq!(celular.get("/conta").local(), Some("/entrar?volta=%2Fconta"));

    // Sair de todos: o celular, que entrou de novo, sai; este fica.
    celular.envia("/entrar", "/entrar", "email=ana%40x.com&senha=outra-senha-longa");
    assert_eq!(celular.get("/conta").status, 200);
    ana.envia("/conta", "/conta/sair-de-todos", "");
    assert!(ana.get("/conta").corpo.contains("Os outros aparelhos saíram da conta."));
    assert_eq!(celular.get("/conta").status, 303);

    // O e-mail do cadastro (T181): o link abre a página, e só o botão
    // confirma. Um link mexido não vale.
    assert!(ana.get("/conta").corpo.contains("O e-mail ainda não foi confirmado"));
    let email = log.email("Confirme o seu e-mail", 1);
    assert!(email.contains("\"para\":\"ana@x.com\""), "{email}");
    let confirmar = link(&email, e);
    assert!(confirmar.starts_with("/confirmar?passe="), "{confirmar}");
    let passe = confirmar.split_once('=').expect("passe").1.to_string();
    let mut correio = Aparelho::novo(e);
    assert_eq!(correio.get(&confirmar).status, 200);
    assert!(ana.get("/conta").corpo.contains("O e-mail ainda não foi confirmado"), "abrir o link não confirma");
    correio.envia(&confirmar, "/confirmar", &format!("passe=x{passe}"));
    assert_eq!(correio.erro("/confirmar", "passe"), "este link venceu; entre na conta e peça outro");
    let r = correio.envia(&confirmar, "/confirmar", &format!("passe={passe}"));
    assert_eq!((r.status, r.local()), (303, Some("/conta")));
    assert!(!ana.get("/conta").corpo.contains("ainda não foi confirmado"));

    // Esqueci a senha: a mesma resposta com e sem conta, e só quem tem conta
    // recebe o link. O de confirmar não serve para trocar.
    let mut esquecida = Aparelho::novo(e);
    let aviso = "Se há uma conta com este e-mail, o link para trocar a senha chega em instantes.";
    for quem in ["ninguem%40x.com", "Ana%40x.com"] {
        let r = esquecida.envia("/esqueci", "/esqueci", &format!("email={quem}"));
        assert_eq!((r.status, r.local()), (303, Some("/esqueci")), "{quem}");
        assert!(esquecida.get("/esqueci").corpo.contains(aviso), "{quem}");
    }
    let redefinir = link(&log.email("Trocar a senha", 1), e);
    assert!(redefinir.starts_with("/redefinir?passe="), "{redefinir}");
    assert!(esquecida.get(&format!("/redefinir?passe={passe}")).corpo.contains("Este link venceu ou já foi usado."));
    assert!(esquecida.get("/redefinir").corpo.contains("Este link venceu ou já foi usado."));
    let passe = redefinir.split_once('=').expect("passe").1.to_string();
    let r = esquecida.envia(&redefinir, "/redefinir", &format!("passe={passe}&nova=curta"));
    assert_eq!(r.local(), Some(redefinir.as_str()), "o erro volta à página do link");
    assert_eq!(esquecida.erro(&redefinir, "nova"), "deve ter entre 12 e 128 caracteres");
    // Outra aba com o mesmo link, aberta antes da troca.
    let mut outra_aba = Aparelho::novo(e);
    let antes = outra_aba.get(&redefinir).corpo;
    assert!(antes.contains("name=\"nova\""), "{antes}");
    // A recusa não gasta o link: ele ainda vale para a senha boa.
    esquecida.envia(&redefinir, "/redefinir", &format!("passe={passe}&nova=qwertyqwerty"));
    assert_eq!(esquecida.erro(&redefinir, "nova"), muito_usada);
    let r = esquecida.envia(&redefinir, "/redefinir", &format!("passe={passe}&nova=senha-redefinida-1"));
    assert_eq!((r.status, r.local()), (303, Some("/entrar")));
    assert!(esquecida.get("/entrar").corpo.contains("Senha trocada. Entre com a nova."));
    // O link vale uma vez: a outra aba, com o formulário já aberto, não troca.
    assert!(outra_aba.get(&redefinir).corpo.contains("Este link venceu ou já foi usado."));
    let csrf = antes.split("name=\"_csrf\" value=\"").nth(1).and_then(|s| s.split('"').next()).expect("csrf");
    outra_aba.pede("POST", "/redefinir", &format!("_csrf={csrf}&_volta=%2Fredefinir&passe={passe}&nova=senha-do-intruso"));
    // Quem estava na conta saiu, a senha velha não entra, e a nova entra.
    assert_eq!(ana.get("/conta").status, 303);
    ana.envia("/entrar", "/entrar", "email=ana%40x.com&senha=outra-senha-longa");
    assert_eq!(ana.erro("/entrar", "senha"), "e-mail ou senha incorretos");
    let r = ana.envia("/entrar", "/entrar", "email=ana%40x.com&senha=senha-redefinida-1");
    assert_eq!(r.local(), Some("/"));
    // Os avisos: o da troca pela conta e o desta. O pedido do e-mail sem
    // conta não mandou nada, e o quarto pedido na hora é ignorado.
    log.email("A sua senha foi trocada", 2);
    for _ in 0..3 {
        esquecida.envia("/esqueci", "/esqueci", "email=ana%40x.com");
    }
    log.email("Trocar a senha", 3);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(log.quantos("Trocar a senha"), 3);
    assert_eq!(log.quantos("A sua senha foi trocada"), 2);
    let tudo = log.0.lock().expect("log").join("\n");
    assert!(!tudo.contains("\"nivel\":\"erro\"") && !tudo.contains("ninguem@x.com"), "{tudo}");

    // O limite: 5 por e-mail neste endereço; outro e-mail ainda passa.
    let mut intruso = Aparelho::novo(e);
    for i in 1..=5 {
        intruso.envia("/entrar", "/entrar", &format!("email=ana%40x.com&senha=errada{i}"));
        assert_eq!(intruso.erro("/entrar", "senha"), "e-mail ou senha incorretos", "tentativa {i}");
    }
    let r = intruso.envia("/entrar", "/entrar", "email=ana%40x.com&senha=senha-redefinida-1");
    assert_eq!(r.local(), Some("/entrar"), "a certa, depois do limite, não entra");
    assert_eq!(intruso.erro("/entrar", "email"), "muitas tentativas; espere alguns minutos e tente de novo");
    intruso.envia("/entrar", "/entrar", "email=bia%40x.com&senha=x");
    assert_eq!(intruso.erro("/entrar", "senha"), "e-mail ou senha incorretos");

    // A autorização: sem login vai para entrar; a Ana entra e recebe o 403
    // com a página, até as sementes a porem no grupo (duas vezes: não
    // duplica nada).
    assert_eq!(Aparelho::novo(e).get("/admin").local(), Some("/entrar?volta=%2Fadmin"));
    let negado = ana.pede_html("/admin");
    assert_eq!(negado.status, 403);
    assert!(negado.corpo.contains("Você não tem permissão para isto."), "{}", negado.corpo);
    for _ in 0..2 {
        let semear = Command::new(dir.join("site"))
            .arg("semear")
            .env("TITAN_BANCO_URL", &banco)
            .env("TITAN_SEGREDO", segredo)
            .env("TITAN_SMTP_URL", "log:")
            .output()
            .expect("semear");
        assert!(semear.status.success(), "{}", String::from_utf8_lossy(&semear.stderr));
    }
    let painel = ana.get("/admin");
    assert_eq!((painel.status, painel.corpo.as_str()), (200, "<h1>Painel</h1>"));
    assert_eq!(celular.get("/admin").status, 303, "o celular saiu de todos");

    // O admin automático (T182) por cima das contas geradas: só quem
    // administra entra, a senha não aparece, e os grupos se ligam ali.
    assert_eq!(Aparelho::novo(e).get("/gestao").local(), Some("/entrar?volta=%2Fgestao"));
    let usuarios = ana.get("/gestao/usuario");
    assert!(usuarios.status == 200 && usuarios.corpo.contains("ana@x.com"), "{}", usuarios.corpo);
    assert!(!usuarios.corpo.contains("/gestao/usuario/novo") && !usuarios.corpo.contains("argon2"), "{}", usuarios.corpo);
    let ficha = ana.get("/gestao/usuario/1").corpo;
    assert!(ficha.contains("action=\"/gestao/usuario/1/grupos\"") && ficha.contains("administradores"), "{ficha}");
    assert!(!ficha.to_lowercase().contains("resumo"), "{ficha}");

    // O formulário de cadastro valida no navegador: o `contas.js` leva os
    // records, e não a senha nem o limite.
    let pagina = ana.get("/cadastrar").corpo;
    let js = pagina
        .split('"')
        .find(|p| p.starts_with("/_titan/contas.") && p.ends_with(".js"))
        .expect("o contas.js no importmap")
        .to_string();
    let modulo = ana.get(&js).corpo;
    assert!(modulo.contains("class Cadastro"), "{modulo}");
    assert!(!modulo.contains("limite") && !modulo.contains("argon2"), "{modulo}");

    let _ = std::fs::remove_dir_all(&base);
}
