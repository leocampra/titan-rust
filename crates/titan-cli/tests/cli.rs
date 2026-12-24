//! Testes da CLI `titan` (T132): o binário de verdade, num diretório
//! temporário. O build do Cargo vai para um diretório compartilhado dentro
//! do `target/` (`CARGO_TARGET_TMPDIR`), como a CLI faz com o
//! `TITAN_TARGET_DIR`: o axum compila uma vez, não uma por teste.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn titan() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_titan"));
    c.env(
        "TITAN_TARGET_DIR",
        Path::new(env!("CARGO_TARGET_TMPDIR")).join("titan-alvo"),
    );
    c
}

fn temp(rotulo: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("titan-cli-{rotulo}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("cria o diretório");
    dir
}

fn get(endereco: &str, caminho: &str) -> String {
    let mut c = std::net::TcpStream::connect(endereco).expect("conecta");
    write!(
        c,
        "GET {caminho} HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n"
    )
    .expect("envia");
    let mut r = String::new();
    c.read_to_string(&mut r).expect("lê");
    r.split_once("\r\n\r\n")
        .map(|(_, b)| b.to_string())
        .unwrap_or_default()
}

#[test]
fn novo_cria_o_esqueleto_e_rotas_le_sem_compilar() {
    let dir = temp("novo");
    let saida = titan()
        .args(["novo", "loja"])
        .current_dir(&dir)
        .output()
        .expect("titan novo");
    assert!(
        saida.status.success(),
        "{}",
        String::from_utf8_lossy(&saida.stderr)
    );
    for arquivo in [
        "titan.toml",
        "src/app.titan",
        "src/saudacoes.titan",
        ".gitignore",
    ] {
        assert!(dir.join("loja").join(arquivo).is_file(), "falta {arquivo}");
    }
    let repetido = titan()
        .args(["novo", "loja"])
        .current_dir(&dir)
        .output()
        .expect("titan novo");
    assert!(!repetido.status.success());
    assert!(String::from_utf8_lossy(&repetido.stderr).contains("já existe"));
    let errado = titan()
        .args(["novo", "Loja"])
        .current_dir(&dir)
        .output()
        .expect("titan novo");
    assert!(String::from_utf8_lossy(&errado.stderr).contains("não serve de nome de projeto"));

    let rotas = titan()
        .args(["rotas", "loja"])
        .current_dir(&dir)
        .output()
        .expect("titan rotas");
    assert_eq!(
        String::from_utf8_lossy(&rotas.stdout),
        "GET     /api/saudacoes/{nome}  saudacoes.para\n\
         POST    /api/saudacoes         saudacoes.cria\n\
         GET     /                      inicio\n"
    );
    // Sem compilar Rust: nada de `build/`.
    assert!(!dir.join("loja/build").exists());
    let sem_projeto = titan()
        .arg("rotas")
        .current_dir(&dir)
        .output()
        .expect("titan rotas");
    assert!(String::from_utf8_lossy(&sem_projeto.stderr).contains("não tem um titan.toml"));
    let desconhecido = titan().arg("xyz").output().expect("titan xyz");
    assert!(!desconhecido.status.success());
    let _ = std::fs::remove_dir_all(&dir);
}

/// `titan servir`: sobe, responde, recompila ao salvar e troca o servidor;
/// com erro de compilação, o anterior segue no ar.
#[cfg(unix)]
#[test]
fn servir_recompila_e_troca_o_servidor_ao_salvar() {
    use std::os::unix::process::CommandExt;
    let dir = temp("servir");
    assert!(
        titan()
            .args(["novo", "app"])
            .current_dir(&dir)
            .status()
            .expect("novo")
            .success()
    );
    let projeto = dir.join("app");
    let mut filho = titan()
        .arg("servir")
        .arg(&projeto)
        .env("TITAN_ENDERECO", "127.0.0.1:0")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Um grupo de processos próprio: no fim, o `kill` do grupo leva a
        // CLI e o servidor que ela subiu.
        .process_group(0)
        .spawn()
        .expect("titan servir");
    let grupo = filho.id();
    // O stderr (o build e o log) lido numa thread: o pipe nunca enche, e o
    // fim do teste não espera por ele.
    let mut pipe_de_erro = filho.stderr.take().expect("stderr");
    let leitor = std::thread::spawn(move || {
        let mut texto = String::new();
        let _ = pipe_de_erro.read_to_string(&mut texto);
        texto
    });
    let mut linhas = BufReader::new(filho.stdout.take().expect("stdout")).lines();
    let mut proximo_endereco = || loop {
        let linha = linhas.next().expect("o servidor subiu").expect("linha");
        if let Some(e) = linha.strip_prefix("Titan Web ouvindo em http://") {
            return e.to_string();
        }
    };
    let e = proximo_endereco();
    assert_eq!(
        get(&e, "/api/saudacoes/ana"),
        "{\"nome\":\"ana\",\"texto\":\"Olá, ana!\"}"
    );

    let fonte = projeto.join("src/saudacoes.titan");
    let original = std::fs::read_to_string(&fonte).expect("lê");
    std::fs::write(&fonte, original.replace("\"Olá, \"", "\"Oi, \"")).expect("grava");
    let e = proximo_endereco();
    assert_eq!(
        get(&e, "/api/saudacoes/ana"),
        "{\"nome\":\"ana\",\"texto\":\"Oi, ana!\"}"
    );

    // Um erro de sintaxe: o servidor atual continua respondendo.
    std::fs::write(
        &fonte,
        original.replace("return para(nova.nome)", "return para("),
    )
    .expect("grava");
    std::thread::sleep(std::time::Duration::from_secs(2));
    assert_eq!(
        get(&e, "/api/saudacoes/bia"),
        "{\"nome\":\"bia\",\"texto\":\"Oi, bia!\"}"
    );

    // `--` antes do grupo: sem ele, o `kill` do procps lê `-<pid>` como
    // opção e manda o sinal para o próprio grupo — o do `cargo test`.
    let _ = Command::new("kill")
        .args(["-s", "TERM", "--", &format!("-{grupo}")])
        .status();
    let _ = filho.wait();
    let erros = leitor.join().expect("o leitor do stderr");
    assert!(erros.contains("o servidor anterior segue no ar"), "{erros}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `titan construir`: o binário release fica na pasta do projeto.
#[test]
fn construir_poe_o_binario_na_pasta_do_projeto() {
    let dir = temp("construir");
    assert!(
        titan()
            .args(["novo", "app"])
            .current_dir(&dir)
            .status()
            .expect("novo")
            .success()
    );
    let saida = titan()
        .args(["construir", "app"])
        .current_dir(&dir)
        .output()
        .expect("construir");
    assert!(
        saida.status.success(),
        "{}",
        String::from_utf8_lossy(&saida.stderr)
    );
    let binario = dir.join("app/app");
    assert_eq!(String::from_utf8_lossy(&saida.stdout).trim(), "app/app");
    let rotas = Command::new(&binario)
        .arg("rotas")
        .output()
        .expect("./app rotas");
    assert!(String::from_utf8_lossy(&rotas.stdout).contains("/api/saudacoes/{nome}"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// T153: `titan migracao criar` escreve a próxima migração pelos modelos (de
/// mais de um módulo), `estado` diz se os modelos mudaram e `sql` mostra o
/// SQL de cada banco do manifesto. Nada disso compila Rust nem abre banco.
#[test]
fn migracao_criar_estado_e_sql() {
    let dir = temp("migracao");
    std::fs::create_dir_all(dir.join("src")).expect("cria src/");
    let escreve = |nome: &str, texto: &str| std::fs::write(dir.join(nome), texto).expect("escreve");
    escreve(
        "titan.toml",
        "[pacote]\nnome = \"fin\"\nprincipal = \"src/app.titan\"\n\n[modulos]\ncontas = \"src/contas.titan\"\n\n\
         [web]\nbancos = [\"postgres\", \"mysql\"]\n",
    );
    escreve("src/contas.titan", "modelo Conta\n    banco: string  tamanho 1..60, unico\nend\n");
    escreve(
        "src/app.titan",
        "import contas\n\nmodelo Gasto\n    descricao: string  tamanho 1..200\n    conta: contas.Conta\nend\n\n\
         function conta(): integer\n    return Gasto.contar()\nend\n\nrotas api \"/api\"\n    get \"/contar\" -> conta\nend\n",
    );
    let roda = |args: &[&str]| {
        let saida = titan().args(args).current_dir(&dir).output().expect("titan migracao");
        (
            saida.status.code(),
            String::from_utf8_lossy(&saida.stdout).into_owned(),
            String::from_utf8_lossy(&saida.stderr).into_owned(),
        )
    };

    let (st, saida, _) = roda(&["migracao", "estado"]);
    assert_eq!(st, Some(0));
    assert_eq!(
        saida,
        "o projeto não tem migrações.\n\
         os modelos mudaram desde a última migração (3 operações): rode `titan migracao criar`.\n\
         \x20 + tabela conta (id, banco)\n\
         \x20 + tabela gasto (id, descricao, conta_id)\n\
         \x20 + índice uq_conta_banco em conta (banco), único\n\
         O que cada banco tem aplicado: `./<programa> migracao estado`, com TITAN_BANCO_URL.\n"
    );
    let (st, saida, _) = roda(&["migracao", "criar"]);
    assert_eq!(st, Some(0));
    assert!(saida.starts_with("criada: migracoes/0001_inicial.toml\n"), "{saida}");
    let arquivo = std::fs::read_to_string(dir.join("migracoes/0001_inicial.toml")).expect("a migração");
    assert!(
        arquivo.contains("{ nome = \"conta_id\", tipo = \"inteiro\", referencia = \"conta\" }"),
        "{arquivo}"
    );
    assert_eq!(
        roda(&["migracao", "criar"]).1,
        "os modelos batem com as migrações: nenhuma migração criada.\n"
    );

    // Uma coluna obrigatória nova, sem `padrao`: a migração sai, com o aviso.
    escreve(
        "src/contas.titan",
        "modelo Conta\n    banco: string  tamanho 1..60, unico\n    agencia: integer\nend\n",
    );
    let (_, saida, _) = roda(&["migracao", "estado"]);
    assert!(
        saida.contains("os modelos mudaram desde a última migração (1 operação)"),
        "{saida}"
    );
    let (st, saida, erro) = roda(&["migracao", "criar", "agencia"]);
    assert_eq!(st, Some(0), "{erro}");
    assert_eq!(
        saida,
        "criada: migracoes/0002_agencia.toml\n  + coluna conta.agencia: inteiro\n"
    );
    assert!(erro.starts_with("titan: aviso: "), "{erro}");
    let (st, saida, _) = roda(&["migracao", "sql", "2"]);
    assert_eq!(st, Some(0));
    assert!(
        saida.starts_with("-- 0002_agencia: aplicar no Postgres\n"),
        "{saida}"
    );
    assert!(saida.contains("\n-- 0002_agencia: aplicar no MySQL\n"), "{saida}");
    assert!(
        saida.contains("ALTER TABLE \"conta\" ALTER COLUMN \"agencia\" SET NOT NULL;"),
        "{saida}"
    );
    let (_, saida, _) = roda(&["migracao", "sql", "0002_agencia", "--banco", "sqlite", "--reverter"]);
    assert!(
        saida.starts_with("-- 0002_agencia: reverter no SQLite\n"),
        "{saida}"
    );

    // Os erros.
    let (st, _, erro) = roda(&["migracao", "criar", "Nome-Ruim"]);
    assert_eq!(st, Some(1));
    assert_eq!(
        erro,
        "titan: 'Nome-Ruim' não serve de nome de migração: use letras minúsculas, dígitos e '_'.\n"
    );
    let (st, _, erro) = roda(&["migracao", "sql", "7"]);
    assert_eq!(st, Some(1));
    assert!(erro.starts_with("titan: não há a migração '7'"), "{erro}");
    let (st, _, erro) = roda(&["migracao", "aplicar"]);
    assert_eq!(st, Some(1));
    assert!(erro.contains("./<programa> migracao aplicar"), "{erro}");
    let _ = std::fs::remove_dir_all(&dir);
}
