//! A capability `limite` (T170): o limite de tentativas.
//!
//! `limite.tenta(chave, maximo, segundos)` diz se mais uma tentativa cabe na
//! janela, e a conta. A janela é deslizante, pela aproximação de duas janelas
//! fixas (a anterior pesa pela parte dela que ainda cai na janela): memória
//! constante por chave, e nenhum degrau na virada da janela que deixe passar
//! o dobro. A tentativa recusada não conta.
//!
//! `limite.zera(chave)` esquece a chave: o login que deu certo zera o
//! contador do e-mail.
//!
//! O limite é por processo: com duas réplicas, cada uma conta o seu (a lista
//! de segurança registra). Uma requisição que falha não desfaz a contagem.
//! Com o teto de chaves cheio, as chaves vencidas saem; se ainda não couber,
//! a tentativa é recusada: cheio, o limite fecha, e não abre.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// O teto de chaves na memória.
const TETO: usize = 100_000;

#[derive(Clone, Copy, Debug)]
struct Janela {
    /// A duração, em milissegundos.
    duracao: u64,
    /// O início da janela atual, em múltiplos da duração.
    inicio: u64,
    atual: u64,
    anterior: u64,
}

impl Janela {
    fn nova(duracao: u64, agora: u64) -> Self {
        Janela { duracao, inicio: agora / duracao * duracao, atual: 0, anterior: 0 }
    }

    /// Passa para a janela de agora.
    fn avanca(&mut self, agora: u64) {
        let inicio = agora / self.duracao * self.duracao;
        if inicio == self.inicio {
            return;
        }
        self.anterior = if inicio == self.inicio + self.duracao { self.atual } else { 0 };
        self.atual = 0;
        self.inicio = inicio;
    }

    /// As tentativas estimadas na janela que termina agora. A parte da
    /// anterior é arredondada para cima: na dúvida, conta.
    fn estimativa(&self, agora: u64) -> u64 {
        let passou = agora - self.inicio;
        let peso = self.anterior * (self.duracao - passou);
        self.atual + peso.div_ceil(self.duracao)
    }

    /// A janela já não guarda nada que conte.
    fn vencida(&self, agora: u64) -> bool {
        agora >= self.inicio + 2 * self.duracao
    }
}

#[derive(Default)]
struct Tabela {
    /// Por chave, uma janela por duração (a mesma chave com dois limites).
    chaves: HashMap<String, Vec<Janela>>,
}

impl Tabela {
    fn tenta(&mut self, chave: &str, maximo: i64, segundos: i64, agora: u64) -> bool {
        if segundos < 1 {
            titan_runtime::abortar(&format!(
                "limite.tenta: a janela precisa ser de pelo menos 1 segundo (veio {segundos})."
            ));
        }
        if maximo < 1 {
            return false;
        }
        let duracao = (segundos as u64).saturating_mul(1000);
        if !self.chaves.contains_key(chave) && self.chaves.len() >= TETO {
            self.chaves.retain(|_, js| {
                js.retain(|j| !j.vencida(agora));
                !js.is_empty()
            });
            if self.chaves.len() >= TETO {
                return false;
            }
        }
        let janelas = self.chaves.entry(chave.to_string()).or_default();
        let janela = match janelas.iter_mut().position(|j| j.duracao == duracao) {
            Some(i) => &mut janelas[i],
            None => {
                janelas.push(Janela::nova(duracao, agora));
                janelas.last_mut().expect("acabou de entrar")
            }
        };
        janela.avanca(agora);
        if janela.estimativa(agora) >= maximo as u64 {
            return false;
        }
        janela.atual += 1;
        true
    }

    fn zera(&mut self, chave: &str) {
        self.chaves.remove(chave);
    }
}

static TABELA: LazyLock<Mutex<Tabela>> = LazyLock::new(Default::default);

fn tabela() -> std::sync::MutexGuard<'static, Tabela> {
    TABELA.lock().unwrap_or_else(|e| e.into_inner())
}

/// `limite.tenta(chave, maximo, segundos)`: cabe mais uma? Se cabe, conta.
pub fn tenta(chave: &str, maximo: i64, segundos: i64) -> bool {
    tabela().tenta(chave, maximo, segundos, crate::monotonico_ms())
}

/// `limite.zera(chave)`: esquece as tentativas da chave.
pub fn zera(chave: &str) {
    tabela().zera(chave);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conta_ate_o_maximo_e_recusa() {
        let mut t = Tabela::default();
        for _ in 0..5 {
            assert!(t.tenta("ip:1", 5, 60, 1_000));
        }
        assert!(!t.tenta("ip:1", 5, 60, 1_000));
        // Outra chave não é afetada.
        assert!(t.tenta("ip:2", 5, 60, 1_000));
        // Zerar libera.
        t.zera("ip:1");
        assert!(t.tenta("ip:1", 5, 60, 1_000));
    }

    #[test]
    fn a_janela_desliza_sem_degrau() {
        let mut t = Tabela::default();
        // Cinco no fim da janela [0, 60 s).
        for _ in 0..5 {
            assert!(t.tenta("k", 5, 60, 59_000));
        }
        // Logo depois da virada, a anterior ainda pesa quase toda: recusa.
        assert!(!t.tenta("k", 5, 60, 61_000));
        // Na metade da janela seguinte, ela pesa 2,5: cabem 2.
        assert!(t.tenta("k", 5, 60, 90_000));
        assert!(t.tenta("k", 5, 60, 90_000));
        assert!(!t.tenta("k", 5, 60, 90_000));
        // Duas janelas depois, nada conta.
        for _ in 0..5 {
            assert!(t.tenta("k", 5, 60, 200_000));
        }
    }

    #[test]
    fn a_mesma_chave_com_dois_limites() {
        let mut t = Tabela::default();
        for _ in 0..3 {
            assert!(t.tenta("e", 3, 60, 0));
        }
        // O de 60 s está cheio; o de uma hora, não.
        assert!(!t.tenta("e", 3, 60, 0));
        assert!(t.tenta("e", 10, 3600, 0));
    }

    #[test]
    fn maximo_zero_recusa_e_a_recusada_nao_conta() {
        let mut t = Tabela::default();
        assert!(!t.tenta("z", 0, 60, 0));
        assert!(t.tenta("y", 1, 60, 0));
        for _ in 0..10 {
            assert!(!t.tenta("y", 1, 60, 0));
        }
        // As recusadas não esticaram o bloqueio.
        assert!(t.tenta("y", 1, 60, 120_000));
    }

    #[test]
    fn o_teto_cheio_limpa_as_vencidas_e_depois_fecha() {
        let mut t = Tabela::default();
        for i in 0..TETO {
            assert!(t.tenta(&format!("k{i}"), 1, 1, 0));
        }
        // Cheio, e nada venceu: a chave nova é recusada.
        assert!(!t.tenta("nova", 1, 1, 500));
        // Depois de duas janelas, as vencidas saem e a nova entra.
        assert!(t.tenta("nova", 1, 1, 2_000));
        assert_eq!(t.chaves.len(), 1);
    }
}
