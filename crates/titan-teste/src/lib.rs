//! A capability `teste` e o corredor do `titan testar` (T188, T189).
//!
//! `titan testar` compila o programa com os módulos de `testes/`, e o
//! executável que sai dali começa por [`principal`]: sem argumentos, ele é o
//! **corredor**, que chama a si mesmo uma vez para cada teste.
//!
//! **Um processo por teste**, cada um na sua pasta e com o seu banco: o
//! estado dos módulos, o cache, os limites e o banco começam do zero sem o
//! autor limpar nada, um `abortar` ou um laço sem fim só derruba o teste
//! dele, e os testes rodam ao mesmo tempo.
//!
//! As conferências ([`igual`], [`confere`], [`contem`], [`falha`]) param o
//! teste na primeira que não vale, com o arquivo e a linha dela: o gerador
//! os põe no primeiro argumento.
//!
//! Para um programa com `rotas`, há o [`Navegador`], que pede as páginas ao
//! roteador do programa dentro do processo; as tarefas que ficaram na fila
//! ([`roda_tarefas`]) e os e-mails que saíram ([`emails`]). Este crate não
//! depende do servidor nem do banco: o `main` gerado diz como chamá-los
//! ([`Programa`]).

mod confere;
mod corredor;
mod navegador;
mod pagina;
mod segundo_plano;

use std::pin::Pin;
use std::sync::OnceLock;

pub use confere::{confere, contem, falha, igual};
pub use corredor::principal;
pub use navegador::{Navegador, Resposta, navegador};
pub use pagina::campo;
pub use segundo_plano::{Email, emails, roda_tarefas};

/// Um futuro do programa, na thread do teste.
pub type Futuro<T> = Pin<Box<dyn Future<Output = T>>>;

/// Uma `function teste_x()` de um módulo de `testes/`.
pub struct Teste {
    /// `testes/gastos.titan`.
    pub arquivo: &'static str,
    /// `teste_soma_do_mes`.
    pub nome: &'static str,
    pub linha: usize,
    pub roda: fn() -> Futuro<Result<(), titan_runtime::Erro>>,
}

/// O status, os cabeçalhos e o corpo de uma resposta.
pub type Respondido = (u16, Vec<(String, String)>, Vec<u8>);

/// Um pedido ao programa.
pub struct Pedido {
    pub metodo: String,
    pub caminho: String,
    pub cabecalhos: Vec<(String, String)>,
    pub corpo: Vec<u8>,
}

/// [`Programa::prepara`].
pub type Prepara = fn() -> Futuro<Result<(), String>>;
/// [`Programa::atende`].
pub type Atende = fn(Pedido) -> Futuro<Result<Respondido, String>>;
/// [`Programa::entra`].
pub type Entra = fn(i64, i64) -> (String, String);
/// [`Programa::tarefas`].
pub type RodaTarefas = fn() -> Futuro<Result<i64, String>>;

/// O programa em teste, como o `main` gerado o descreve. O que ele não tem
/// (um servidor, um banco, tarefas) é `None`.
pub struct Programa {
    pub testes: &'static [Teste],
    /// As variáveis que a configuração do programa exige, com um valor de
    /// teste.
    pub ambiente: &'static [(&'static str, &'static str)],
    /// O que o servidor faria ao subir: abrir o banco, conferir as migrações
    /// e a configuração.
    pub prepara: Prepara,
    /// Aplica as migrações no banco de `TITAN_BANCO_URL`; devolve o código de
    /// saída.
    pub migra: Option<fn() -> i32>,
    /// Atende um pedido, sem porta.
    pub atende: Option<Atende>,
    /// O cookie de um usuário que entrou, pelo id e pela versão da sessão.
    pub entra: Option<Entra>,
    /// Roda o que está na fila e devolve quantas tarefas foram.
    pub tarefas: Option<RodaTarefas>,
}

/// O programa deste processo.
static PROGRAMA: OnceLock<Programa> = OnceLock::new();

/// O endereço do programa nos testes (`TITAN_URL`).
const URL: &str = "http://localhost";

/// A pasta do teste em andamento, que o corredor criou.
const PASTA: &str = "TITAN_TESTE_PASTA";

/// Uma parte do programa, ou a parada do teste com o motivo de ela faltar.
fn parte<T: Copy>(qual: impl Fn(&Programa) -> Option<T>, falta: &str) -> T {
    match PROGRAMA.get().and_then(qual) {
        Some(p) => p,
        None => titan_runtime::abortar(falta),
    }
}
