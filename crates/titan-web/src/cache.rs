//! A capability `cache` (T180): textos na memória do processo, com prazo e
//! teto de tamanho.
//!
//! - `cache.le(chave)`: o texto, ou `nil` se não está ou se venceu;
//! - `cache.guarda(chave, valor, segundos)`;
//! - `cache.esquece(chave)`.
//!
//! O teto é o `TITAN_CACHE_MB` (64 se não dito); quando enche, sai o que
//! está há mais tempo sem ser lido. Cada processo tem o seu cache: com mais
//! de uma réplica, `esquece` só vale na que o chamou, e as outras esperam o
//! prazo.
//!
//! **A sorte da requisição.** O que ela guarda só entra se ela der certo: um
//! valor lido de uma transação desfeita nunca aparece para as outras. O que
//! ela esquece sai na hora e de novo no fim, porque outra requisição pode
//! ter guardado o valor velho antes da confirmação.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::ao_fim;

const PADRAO_MB: usize = 64;

/// O que cada entrada custa além dos textos (a tabela, a ordem, os
/// ponteiros): um número redondo, para o teto valer na memória de verdade.
const CUSTO_FIXO: usize = 160;

struct Entrada {
    valor: Arc<str>,
    vence: Instant,
    /// A posição na ordem de uso.
    vez: u64,
}

/// O cache em si: a tabela e a ordem de uso.
struct Cache {
    teto: usize,
    usado: usize,
    entradas: HashMap<Arc<str>, Entrada>,
    /// Da menos para a mais recente.
    ordem: BTreeMap<u64, Arc<str>>,
    proxima: u64,
}

impl Cache {
    fn novo(teto: usize) -> Cache {
        Cache { teto, usado: 0, entradas: HashMap::new(), ordem: BTreeMap::new(), proxima: 0 }
    }

    fn custo(chave: &str, valor: &str) -> usize {
        chave.len() + valor.len() + CUSTO_FIXO
    }

    fn vez(&mut self) -> u64 {
        self.proxima += 1;
        self.proxima
    }

    fn le(&mut self, chave: &str, agora: Instant) -> Option<Arc<str>> {
        let vez = self.vez();
        let entrada = self.entradas.get_mut(chave)?;
        if entrada.vence <= agora {
            self.tira(chave);
            return None;
        }
        let valor = Arc::clone(&entrada.valor);
        let antes = std::mem::replace(&mut entrada.vez, vez);
        if let Some(chave) = self.ordem.remove(&antes) {
            self.ordem.insert(vez, chave);
        }
        Some(valor)
    }

    fn guarda(&mut self, chave: &str, valor: &str, vence: Instant) {
        self.tira(chave);
        let custo = Cache::custo(chave, valor);
        // Um valor maior que o cache inteiro só o esvaziaria.
        if custo > self.teto {
            return;
        }
        while self.usado + custo > self.teto {
            let Some((_, velha)) = self.ordem.pop_first() else {
                break;
            };
            self.tira(&velha);
        }
        let chave: Arc<str> = chave.into();
        let vez = self.vez();
        self.usado += custo;
        self.ordem.insert(vez, Arc::clone(&chave));
        self.entradas.insert(chave, Entrada { valor: valor.into(), vence, vez });
    }

    fn tira(&mut self, chave: &str) {
        if let Some(e) = self.entradas.remove(chave) {
            self.usado -= Cache::custo(chave, &e.valor);
            self.ordem.remove(&e.vez);
        }
    }
}

static CACHE: LazyLock<Mutex<Cache>> =
    LazyLock::new(|| Mutex::new(Cache::novo(teto_do_ambiente().unwrap_or(PADRAO_MB) * 1024 * 1024)));

fn cache() -> MutexGuard<'static, Cache> {
    CACHE.lock().unwrap_or_else(|e| e.into_inner())
}

fn teto_do_ambiente() -> Result<usize, String> {
    match std::env::var("TITAN_CACHE_MB") {
        Err(_) => Ok(PADRAO_MB),
        Ok(s) => s.trim().parse().ok().filter(|n| *n <= 1024 * 1024).ok_or_else(|| {
            format!("TITAN_CACHE_MB é o tamanho do cache em megabytes (0 o desliga), e é '{s}'.")
        }),
    }
}

/// Um `TITAN_CACHE_MB` errado é erro ao subir.
pub(crate) fn confere_teto() -> Option<String> {
    teto_do_ambiente().err()
}

/// `cache.le(chave)`.
pub fn le(chave: &str) -> Option<String> {
    cache().le(chave, Instant::now()).map(|v| v.to_string())
}

/// `cache.guarda(chave, valor, segundos)`.
pub fn guarda(chave: &str, valor: &str, segundos: i64) {
    let prazo = match u64::try_from(segundos) {
        // Até um ano: mais que isso, o relógio do processo não representa
        // em todo sistema.
        Ok(s) if (1..=366 * 86_400).contains(&s) => Duration::from_secs(s),
        _ => titan_runtime::abortar(&format!(
            "cache.guarda: o prazo é de 1 segundo a 366 dias, e veio {segundos}."
        )),
    };
    let vence = Instant::now() + prazo;
    let (c, v) = (chave.to_string(), valor.to_string());
    if !ao_fim::se_confirmar(async move { cache().guarda(&c, &v, vence) }) {
        cache().guarda(chave, valor, vence);
    }
}

/// `cache.esquece(chave)`.
pub fn esquece(chave: &str) {
    cache().tira(chave);
    let c = chave.to_string();
    let _ = ao_fim::se_confirmar(async move { cache().tira(&c) });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn em(t: Instant, s: u64) -> Instant {
        t + Duration::from_secs(s)
    }

    /// A tabela, a ordem e a conta do tamanho dizem a mesma coisa.
    fn confere(c: &Cache) {
        assert_eq!(c.entradas.len(), c.ordem.len());
        assert_eq!(c.usado, c.entradas.iter().map(|(k, e)| Cache::custo(k, &e.valor)).sum::<usize>());
        assert!(c.usado <= c.teto);
        for (vez, chave) in &c.ordem {
            assert_eq!(c.entradas[chave].vez, *vez);
        }
    }

    #[test]
    fn prazo_e_troca() {
        let t = Instant::now();
        let mut c = Cache::novo(10_000);
        c.guarda("a", "1", em(t, 10));
        assert_eq!(c.le("a", em(t, 9)).as_deref(), Some("1"));
        c.guarda("a", "dois", em(t, 20));
        confere(&c);
        assert_eq!(c.le("a", em(t, 19)).as_deref(), Some("dois"));
        assert_eq!(c.le("a", em(t, 20)), None);
        assert_eq!(c.le("b", t), None);
        confere(&c);
        assert_eq!((c.usado, c.entradas.len()), (0, 0));
    }

    #[test]
    fn cheio_sai_o_menos_lido() {
        let t = Instant::now();
        let cada = Cache::custo("k0", "0123456789");
        let mut c = Cache::novo(cada * 3);
        for i in 0..3 {
            c.guarda(&format!("k{i}"), "0123456789", em(t, 60));
        }
        // A k0 volta a ser recente: quem sai é a k1.
        assert!(c.le("k0", t).is_some());
        c.guarda("k3", "0123456789", em(t, 60));
        confere(&c);
        assert_eq!(["k0", "k1", "k2", "k3"].map(|k| c.le(k, t).is_some()), [true, false, true, true]);
        // Um grande tira os que precisa; um maior que o teto não tira nenhum.
        c.guarda("g", &"x".repeat(cada + 20), em(t, 60));
        confere(&c);
        assert!(c.le("g", t).is_some());
        let antes = c.entradas.len();
        c.guarda("enorme", &"x".repeat(cada * 3), em(t, 60));
        assert_eq!(c.entradas.len(), antes);
        confere(&c);
        let mut nada = Cache::novo(0);
        nada.guarda("a", "1", em(t, 60));
        assert_eq!(nada.le("a", t), None);
    }

    #[test]
    fn muitas_operacoes_mantem_a_conta() {
        let t = Instant::now();
        let mut c = Cache::novo(20_000);
        let mut n: u64 = 7;
        for i in 0..20_000u64 {
            n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let chave = format!("c{}", (n >> 33) % 300);
            match (n >> 60) % 4 {
                0 | 1 => c.guarda(&chave, &"v".repeat(((n >> 40) % 200) as usize), em(t, i % 50)),
                2 => {
                    c.le(&chave, em(t, (n >> 50) % 50));
                }
                _ => c.tira(&chave),
            }
            if i % 500 == 0 {
                confere(&c);
            }
        }
        confere(&c);
    }

    #[tokio::test]
    async fn so_entra_se_a_requisicao_der_certo() {
        for deu_certo in [false, true] {
            let chave = format!("t180-{deu_certo}");
            guarda(&chave, "velho", 60);
            let ((), pendentes) = ao_fim::escopo(async {
                esquece(&chave);
                assert_eq!(le(&chave), None);
                guarda(&chave, "novo", 60);
                // Outra requisição guarda o que leu antes da confirmação.
                cache().guarda(&chave, "velho", Instant::now() + Duration::from_secs(60));
            })
            .await;
            assert_eq!(le(&chave).as_deref(), Some("velho"));
            pendentes.conclui(deu_certo).await;
            assert_eq!(le(&chave).as_deref(), Some(if deu_certo { "novo" } else { "velho" }));
        }
    }
}
