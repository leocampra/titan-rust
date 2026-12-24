//! `titan`, a CLI do Titan Web (T132).
//!
//! ```text
//! titan novo <nome>      cria o esqueleto de um projeto web em ./<nome>
//! titan construir [dir]  compila o projeto (release) e põe o binário em dir/
//! titan rotas [dir]      mostra a tabela de rotas, sem compilar Rust
//! titan servir [dir]     compila, sobe o servidor e reinicia ao salvar
//! titan testar [nome]    roda os testes de testes/ (T188)
//! titan migracao ...     cria a próxima migração, mostra o SQL e o estado (T153)
//! titan gerar autenticacao  o módulo de contas no projeto (T173)
//! titan gerar recurso ...   um cadastro inteiro, e o modelo, a página e o componente (T190)
//! titan gerar implantacao   o Dockerfile e o stack.yml (T194)
//! ```
//!
//! Todos usam o `titanc` como biblioteca. O build do Cargo vai para um
//! diretório compartilhado entre projetos (`TITAN_TARGET_DIR`, por padrão
//! `~/.cache/titan/alvo`): o axum e o tokio compilam uma vez só, e não uma
//! por projeto.

mod gerar;
mod migracao;
mod novo;
mod servir;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use titanc::driver::{Alvo, Options};

const AJUDA: &str = "\
titan — o Titan Web

uso:
  titan novo <nome>      cria o esqueleto de um projeto web em ./<nome>
  titan construir [dir]  compila o projeto (release); o binário fica em dir/
  titan rotas [dir]      mostra a tabela de rotas, sem compilar Rust
  titan servir [dir]     compila (rápido, sem otimizar), sobe o servidor e reinicia ao
                         salvar um .titan; o executável de produção é o do `construir`
  titan testar [nome...] roda os testes (as `function teste_x()` de testes/*.titan);
                         com nomes, só os que contêm algum deles
  titan migracao criar [nome]
                         a próxima migração (migracoes/NNNN_nome.toml), pelos modelos
  titan migracao sql <migração> [--banco postgres|mysql|sqlite] [--reverter]
                         o SQL que a migração roda, para revisar
  titan migracao estado  as migrações do projeto e se os modelos mudaram
  titan gerar autenticacao
                         o módulo de contas (cadastro, entrar, sair, trocar a senha,
                         esqueci a senha e confirmar o e-mail),
                         os templates, as rotas e a migração do Usuario
  titan gerar recurso Gasto descricao:string valor:decimal dia:data
                         o cadastro inteiro: o modelo, as páginas de listar, criar, ver,
                         editar e excluir, a migração e os testes. Com
                         dono:contas.Usuario, cada pessoa só vê e só muda o que é dela
  titan gerar modelo | controlador | componente ...
                         uma parte só; `titan gerar` mostra como pedir cada uma
  titan gerar implantacao
                         o Dockerfile e o stack.yml para o Docker Swarm atrás do Traefik

[dir] é a pasta do titan.toml (padrão: a atual); `testar`, `migracao` e `gerar`
rodam na pasta do projeto. Aplicar e reverter é com o binário do servidor:
./<programa> migracao aplicar | reverter [n] | estado | sql <migração>.
As sementes ([web] sementes, com a `function semear()`): ./<programa> semear.
As tarefas em segundo plano (o bloco `tarefas`) rodam no servidor ou, à parte,
com ./<programa> trabalhar.

Variáveis do servidor:
  TITAN_ENDERECO         onde ouve (padrão 127.0.0.1:8000)
  TITAN_SEGREDO          a chave da sessão e dos tokens
  TITAN_PROXIES          as faixas dos proxies confiáveis
  TITAN_BANCO_URL        o banco (sqlite:, postgres:// ou mysql://)
  TITAN_BANCO_POOL       quantas conexões (padrão 10)
  TITAN_MIGRAR           1 aplica ao subir as migrações que faltam (padrão 0)
  TITAN_ARQUIVOS         onde ficam os arquivos enviados: disco:/caminho ou
                         s3://balde?endpoint=... (com TITAN_S3_CHAVE e
                         TITAN_S3_SEGREDO)
  TITAN_SMTP_URL         por onde sai o e-mail: smtps://, smtp:// ou log:
  TITAN_EMAIL_DE         o remetente
  TITAN_TRABALHADORES    quantas tarefas rodam ao mesmo tempo no servidor
                         (padrão 1; 0 só enfileira)
  TITAN_FUSO             o fuso do `todo_dia` (padrão UTC)
  TITAN_CACHE_MB         o teto do `cache`, em megabytes (padrão 64; 0 desliga)
  TITAN_URL              o endereço público do site, que começa os links do
                         `web.url` (https://loja.exemplo.com)
  TITAN_DOCS             0 tira do ar o /docs e o /openapi.json (padrão 1)
  TITAN_ESPERA_AO_PARAR  quantos segundos segue atendendo depois da ordem de
                         parar, já com o /_titan/pronto em 503 (padrão 0)
O servidor responde /_titan/saude (está de pé) e /_titan/pronto (o banco
responde e ele não está parando); ./<programa> saude confere o próprio.
Da CLI: TITAN_TARGET_DIR (o build compartilhado do Cargo; padrão
~/.cache/titan/alvo).
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let resultado = match args.first().map(String::as_str) {
        Some("novo") => match args.get(1) {
            Some(nome) => novo::criar(Path::new("."), nome),
            None => Err("'titan novo' precisa do nome do projeto: titan novo <nome>.".to_string()),
        },
        Some("construir") => projeto(&args).and_then(|dir| {
            construir(&dir).map(|binario| {
                println!("{}", binario.display());
            })
        }),
        Some("rotas") => projeto(&args).and_then(|dir| rotas(&dir)),
        Some("servir") => projeto(&args).and_then(|dir| servir::servir(&dir)),
        // O código de saída é o dos testes: 0 se todos passaram.
        Some("testar") => match projeto(&args[..1]).and_then(|dir| testar(&dir, &args[1..])) {
            Ok(true) => Ok(()),
            Ok(false) => return ExitCode::FAILURE,
            Err(e) => Err(e),
        },
        Some("migracao") => {
            projeto(&args[..1]).and_then(|dir| migracao::comando(&dir, &args[1..]))
        }
        Some("gerar") => projeto(&args[..1]).and_then(|dir| gerar::comando(&dir, &args[1..])),
        None | Some("ajuda" | "--ajuda" | "-h" | "--help") => {
            print!("{AJUDA}");
            Ok(())
        }
        Some(outro) => Err(format!("comando desconhecido '{outro}'.\n\n{AJUDA}")),
    };
    match resultado {
        Ok(()) => ExitCode::SUCCESS,
        Err(mensagem) => {
            eprintln!("titan: {mensagem}");
            ExitCode::FAILURE
        }
    }
}

/// A pasta do projeto (o segundo argumento, ou a atual), que precisa ter um
/// `titan.toml`.
fn projeto(args: &[String]) -> Result<PathBuf, String> {
    if args.len() > 2 {
        return Err(format!("argumento inesperado: '{}'.", args[2]));
    }
    let dir = PathBuf::from(args.get(1).map(String::as_str).unwrap_or("."));
    if !dir.join(titanc::manifesto::NOME_ARQUIVO).is_file() {
        return Err(format!(
            "'{}' não tem um {}: rode o comando na pasta do projeto, ou crie um com `titan novo`.",
            dir.display(),
            titanc::manifesto::NOME_ARQUIVO
        ));
    }
    Ok(dir)
}

/// As opções do `titanc` para o projeto em `dir`.
/// As opções de quem só confere o projeto ou recompila a cada mudança.
pub(crate) fn opcoes(dir: &Path) -> Options {
    Options {
        input: PathBuf::new(),
        manifesto: Some(dir.to_path_buf()),
        out_dir: dir.to_path_buf(),
        emit_rust: false,
        verbose: false,
        gpu: false,
        alvo: Alvo::Rust,
        node: false,
        emit_js: false,
        rapido: true,
    }
}

/// O diretório de build compartilhado: o de `TITAN_TARGET_DIR`, ou
/// `~/.cache/titan/alvo`. Definido no ambiente do processo, para o `titanc`
/// (e o `cargo` que ele chama) usarem.
pub(crate) fn prepara_build_compartilhado() {
    if std::env::var_os("TITAN_TARGET_DIR").is_some_and(|v| !v.is_empty()) {
        return;
    }
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")));
    if let Some(base) = base {
        // SAFETY: a CLI ainda não abriu nenhuma outra thread; nada lê o
        // ambiente ao mesmo tempo.
        unsafe { std::env::set_var("TITAN_TARGET_DIR", base.join("titan").join("alvo")) };
    }
}

/// `titan construir`: o executável de produção.
pub(crate) fn construir(dir: &Path) -> Result<PathBuf, String> {
    compila(dir, &Options { rapido: false, ..opcoes(dir) })
}

/// O executável do `titan servir`: compila em segundos, sem otimizar o
/// programa.
pub(crate) fn construir_rapido(dir: &Path) -> Result<PathBuf, String> {
    compila(dir, &opcoes(dir))
}

fn compila(dir: &Path, opcoes: &Options) -> Result<PathBuf, String> {
    prepara_build_compartilhado();
    let binario = titanc::driver::compile(opcoes).map_err(|e| e.to_string())?;
    if let Some(aviso) = migracao::aviso_de_modelos(dir) {
        eprintln!("titan: aviso: {aviso}");
    }
    Ok(binario)
}

/// `titan testar`: compila o programa com os módulos de `testes/` e roda o
/// executável, na pasta do projeto. Diz se todos passaram.
fn testar(dir: &Path, filtros: &[String]) -> Result<bool, String> {
    prepara_build_compartilhado();
    let Some(binario) = titanc::driver::compile_testes(&opcoes(dir)).map_err(|e| e.to_string())? else {
        return Err(
            "o projeto não tem testes. Crie um arquivo em testes/ (testes/gastos.titan, por exemplo) com \
             `import teste` e uma `function teste_soma()`."
                .to_string(),
        );
    };
    // O banco dos testes sai das migrações: a que falta é um teste que
    // falha sem dizer por quê.
    if let Some(aviso) = migracao::aviso_de_modelos(dir) {
        eprintln!("titan: aviso: {aviso}");
    }
    let binario = std::path::absolute(&binario).map_err(|e| format!("não deu para achar o executável dos testes: {e}"))?;
    std::process::Command::new(&binario)
        .args(filtros)
        .current_dir(dir)
        .status()
        .map(|s| s.success())
        .map_err(|e| format!("não deu para rodar '{}': {e}", binario.display()))
}

fn rotas(dir: &Path) -> Result<(), String> {
    match titanc::driver::tabela_de_rotas(&opcoes(dir)).map_err(|e| e.to_string())? {
        Some(tabela) => {
            print!("{tabela}");
            Ok(())
        }
        None => Err("o programa não declara `rotas`.".to_string()),
    }
}
