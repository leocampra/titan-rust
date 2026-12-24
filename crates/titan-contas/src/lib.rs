//! As primitivas da autenticação do Titan Web (T170): as capabilities
//! `senha`, `token` e `limite`.
//!
//! O framework dá as peças, e o módulo de contas é do programa
//! (`titan gerar autenticacao`, T173): assim não há tabela escondida, e a
//! migração continua sendo do programa (ADR da F6).
//!
//! - [`senha`]: o resumo com argon2id, a conferência em tempo igual com ou
//!   sem usuário e a pergunta "o resumo é de parâmetros antigos?".
//! - [`token`]: o token aleatório, o resumo que se guarda no banco, e o token
//!   assinado com propósito e validade (o link de redefinição de senha).
//! - [`limite`]: o limite de tentativas numa janela deslizante, na memória
//!   do processo.

pub mod limite;
pub mod senha;
pub mod token;

use std::sync::LazyLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Bytes aleatórios do sistema.
pub(crate) fn aleatorio<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    if getrandom::fill(&mut b).is_err() {
        titan_runtime::abortar("não foi possível ler bytes aleatórios do sistema.");
    }
    b
}

/// Os segundos desde a época, pelo relógio do sistema.
pub(crate) fn agora_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Os milissegundos desde que o processo começou a usar o limite: um
/// relógio que não volta, mesmo que o do sistema seja acertado.
pub(crate) fn monotonico_ms() -> u64 {
    static INICIO: LazyLock<Instant> = LazyLock::new(Instant::now);
    INICIO.elapsed().as_millis() as u64
}

/// Um aviso no log, no formato do servidor (`titan_web`): uma linha JSON.
/// A mensagem é fixa e sem aspas, por isso não precisa de escape.
pub(crate) fn registra_aviso(mensagem: &str) {
    debug_assert!(!mensagem.contains('"') && !mensagem.contains('\\'));
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    eprintln!("{{\"ts\":{ts},\"nivel\":\"aviso\",\"aviso\":\"{mensagem}\"}}");
}
