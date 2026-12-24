//! A capability `senha` (T170): o resumo de senha com argon2id.
//!
//! - `senha.resumo(s)` devolve o formato PHC (`$argon2id$v=19$m=...`), com
//!   um sal aleatório de 16 bytes, nos parâmetros que a OWASP recomenda para
//!   o argon2id: 19 MiB de memória, 2 passadas e 1 via.
//! - `senha.confere(s, resumo)` confere. Um resumo vazio ou que não é de
//!   argon2id confere contra um resumo falso e dá `false`, no mesmo tempo: o
//!   login sem usuário não se distingue, pelo tempo, do login com a senha
//!   errada.
//! - `senha.refazer(resumo)` diz se o resumo foi feito com outros
//!   parâmetros (ou não é de argon2id), para o programa refazê-lo no
//!   próximo login que der certo.
//! - `senha.comum(s)` diz se a senha está entre as mais usadas (T187), pela
//!   lista que vai no binário, ou se é uma repetição ou sequência.
//!
//! O cálculo é caro de propósito (é o que o torna lento para quem tenta
//! adivinhar), e por isso roda fora do executor (`spawn_blocking`), com um
//! semáforo que deixa rodar ao mesmo tempo só um por núcleo: cem logins ao
//! mesmo tempo esperam a vez, e não pedem 1,9 GB de memória de uma vez.

use std::sync::LazyLock;

use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::{Algorithm, Argon2, Params, Version};

/// A memória, em KiB (19 MiB), as passadas e as vias: os da OWASP.
const MEMORIA_KIB: u32 = 19 * 1024;
const PASSADAS: u32 = 2;
const VIAS: u32 = 1;

fn argon() -> Argon2<'static> {
    let params = match Params::new(MEMORIA_KIB, PASSADAS, VIAS, None) {
        Ok(p) => p,
        Err(e) => titan_runtime::abortar(&format!("senha: parâmetros do argon2id inválidos: {e}")),
    };
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

/// O resumo de uma senha que ninguém tem, para conferir contra ele quando
/// não há usuário (ou o resumo guardado está estragado).
static FALSO: LazyLock<String> = LazyLock::new(|| {
    let senha = crate::aleatorio::<32>();
    resumo_agora(&senha)
});

/// Quantos cálculos rodam ao mesmo tempo: um por núcleo.
static VEZ: LazyLock<tokio::sync::Semaphore> = LazyLock::new(|| {
    let nucleos = std::thread::available_parallelism().map_or(1, |n| n.get());
    tokio::sync::Semaphore::new(nucleos)
});

fn resumo_agora(senha: &[u8]) -> String {
    match argon().hash_password(senha) {
        Ok(h) => h.to_string(),
        Err(e) => titan_runtime::abortar(&format!("senha.resumo: o argon2id falhou: {e}")),
    }
}

/// O resumo é de argon2id, num formato que se consegue ler?
fn de_argon2id(resumo: &str) -> Option<PasswordHash> {
    let h = PasswordHash::new(resumo).ok()?;
    (h.algorithm.as_str() == "argon2id").then_some(h)
}

fn confere_agora(senha: &[u8], resumo: &str) -> bool {
    match de_argon2id(resumo) {
        Some(_) => argon().verify_password(senha, resumo).is_ok(),
        None => {
            // O mesmo trabalho, e a resposta é sempre não.
            let _ = argon().verify_password(senha, FALSO.as_str());
            false
        }
    }
}

/// Roda o cálculo fora do executor, na vez dele. Fora de um executor (um
/// programa sem servidor), roda ali mesmo.
async fn fora_do_executor<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let Ok(executor) = tokio::runtime::Handle::try_current() else {
        return f();
    };
    let _vez = VEZ.acquire().await;
    match executor.spawn_blocking(f).await {
        Ok(v) => v,
        Err(e) if e.is_panic() => std::panic::resume_unwind(e.into_panic()),
        Err(_) => titan_runtime::abortar("senha: o cálculo foi cancelado (o servidor está parando)."),
    }
}

/// `senha.resumo(s)`: o resumo em formato PHC, com sal novo.
pub async fn resumo(senha: &str) -> String {
    let senha = senha.as_bytes().to_vec();
    fora_do_executor(move || resumo_agora(&senha)).await
}

/// `senha.confere(s, resumo)`: a senha é a do resumo? Com um resumo vazio
/// ou estragado, `false`, depois do mesmo trabalho.
pub async fn confere(senha: &str, resumo: &str) -> bool {
    let senha = senha.as_bytes().to_vec();
    let resumo = resumo.to_string();
    fora_do_executor(move || confere_agora(&senha, &resumo)).await
}

/// `senha.refazer(resumo)`: o resumo foi feito com outros parâmetros, outro
/// algoritmo ou outra versão (ou não se consegue ler)?
pub fn refazer(resumo: &str) -> bool {
    let Some(h) = de_argon2id(resumo) else {
        return true;
    };
    if h.version != Some(Version::V0x13 as u32) {
        return true;
    }
    match Params::try_from(&h) {
        Ok(p) => p.m_cost() != MEMORIA_KIB || p.t_cost() != PASSADAS || p.p_cost() != VIAS,
        Err(_) => true,
    }
}

/// Os 5 primeiros bytes do SHA-256 de cada senha de 12 caracteres ou mais
/// da lista do SecLists, em ordem (`scripts/senhas-comuns.py`).
static COMUNS: &[u8] = include_bytes!("../dados/senhas-comuns.bin");

/// `senha.comum(s)`: a senha está entre as mais usadas nos vazamentos, ou é
/// uma repetição (`abcabcabcabc`) ou sequência (`123456789012`) que quem testa
/// senhas tenta primeiro? Maiúsculas não contam. A lista só tem senhas de 12
/// caracteres ou mais: a regra de tamanho do programa recusa as menores.
pub fn comum(senha: &str) -> bool {
    use sha2::Digest;
    let senha = senha.to_lowercase();
    if repete(&senha) || em_sequencia(&senha) {
        return true;
    }
    let resumo = sha2::Sha256::digest(senha.as_bytes());
    let (pedacos, _) = COMUNS.as_chunks::<5>();
    pedacos.binary_search_by(|p| p[..].cmp(&resumo[..5])).is_ok()
}

/// Um pedaço de até 4 caracteres, repetido ao menos duas vezes até o fim.
fn repete(senha: &str) -> bool {
    let c: Vec<char> = senha.chars().collect();
    (1..=4).any(|n| c.len() >= 2 * n && c.iter().zip(c.iter().skip(n)).all(|(a, b)| a == b))
}

/// Cada caractere é o vizinho do anterior, sempre para o mesmo lado (o 0
/// vem depois do 9).
fn em_sequencia(senha: &str) -> bool {
    let c: Vec<char> = senha.chars().collect();
    let segue = |a: char, b: char| (a == '9' && b == '0') || u32::from(b) == u32::from(a) + 1;
    c.len() >= 4 && (c.windows(2).all(|p| segue(p[0], p[1])) || c.windows(2).all(|p| segue(p[1], p[0])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn senhas_comuns_repeticoes_e_sequencias() {
        // Da lista, com e sem maiúsculas.
        for s in ["1qaz2wsx3edc", "Q1W2E3R4T5Y6", "qwertyqwerty", "unbelievable", "123456qwerty"] {
            assert!(comum(s), "{s}");
        }
        for s in ["aaaaaaaaaaaa", "121212121212", "AbcAbcAbcAbcA", "123456789012", "210987654321", "abcdefghijklm"] {
            assert!(comum(s), "{s}");
        }
        for s in ["correta cavalo bateria", "uma senha bem nova", "Yh7#kq0Lw!zP", "ação de graças 7", "", "a"] {
            assert!(!comum(s), "{s}");
        }
        // Em ordem e sem repetidos: a busca é binária.
        let (pedacos, sobra) = COMUNS.as_chunks::<5>();
        assert!(sobra.is_empty() && pedacos.len() > 40_000 && pedacos.is_sorted_by(|a, b| a < b));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn resumo_e_confere() {
        let r = resumo("correta horse 123").await;
        assert!(r.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"), "{r}");
        // O sal é novo a cada resumo.
        assert_ne!(r, resumo("correta horse 123").await);
        assert!(confere("correta horse 123", &r).await);
        assert!(!confere("correta horse 124", &r).await);
        assert!(!confere("", &r).await);
        assert!(!refazer(&r));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn resumo_vazio_ou_estragado_da_falso_no_mesmo_tempo() {
        let r = resumo("abc").await;
        let medir = async |resumo: &str| {
            let inicio = std::time::Instant::now();
            let ok = confere("abc", resumo).await;
            (ok, inicio.elapsed())
        };
        // Aquece o resumo falso, que é calculado uma vez.
        let _ = medir("").await;
        let (ok_certo, t_certo) = medir(&r).await;
        let (ok_vazio, t_vazio) = medir("").await;
        let (ok_lixo, t_lixo) = medir("$2b$12$abcdefghijklmnopqrstuv").await;
        assert!(ok_certo && !ok_vazio && !ok_lixo);
        // O mesmo trabalho: nenhum é dez vezes mais rápido que o outro.
        for t in [t_vazio, t_lixo] {
            assert!(t * 10 > t_certo, "{t:?} contra {t_certo:?}");
            assert!(t_certo * 10 > t, "{t_certo:?} contra {t:?}");
        }
    }

    #[test]
    fn refazer_quando_os_parametros_mudaram() {
        // argon2id com memória menor, argon2i, bcrypt e lixo.
        let antigo = Argon2::new(
            Algorithm::Argon2id,
            Version::V0x13,
            Params::new(8 * 1024, 1, 1, None).expect("params"),
        )
        .hash_password(b"x")
        .expect("resumo")
        .to_string();
        assert!(refazer(&antigo));
        let argon2i = Argon2::new(Algorithm::Argon2i, Version::V0x13, Params::default())
            .hash_password(b"x")
            .expect("resumo")
            .to_string();
        assert!(refazer(&argon2i));
        assert!(refazer("$2b$12$abcdefghijklmnopqrstuv"));
        assert!(refazer(""));
        // Um resumo de argon2i nunca confere, mesmo com a senha certa.
        assert!(!confere_agora(b"x", &argon2i));
        // O de parâmetros antigos confere (o programa o refaz em seguida).
        assert!(confere_agora(b"x", &antigo));
    }

    #[test]
    fn fora_de_um_executor_roda_ali_mesmo() {
        let r = futures_executor_simples(resumo("abc"));
        assert!(futures_executor_simples(confere("abc", &r)));
    }

    /// Roda um futuro sem executor do tokio (um programa sem servidor).
    fn futures_executor_simples<F: std::future::Future>(f: F) -> F::Output {
        use std::task::{Context, Poll, Waker};
        let mut f = std::pin::pin!(f);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                return v;
            }
        }
    }
}
