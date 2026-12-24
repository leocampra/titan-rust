//! Capability `tempo` (T116): `import tempo` num programa Titan.
//!
//! É a primeira capability com efeitos, e existe antes de tudo para provar
//! os dois em execução real antes de a F2 trazer rede e banco:
//!
//! - [`esperar`] é **assíncrona** (devolve o controle ao executor enquanto
//!   espera) e **falível** (tempo negativo é erro, nunca `panic`);
//! - [`duracao_ms`] é só **falível**: lê uma duração escrita por gente
//!   (`"250ms"`, `"2s"`, `"1m"`, `"1h"`) — o formato dos prazos de
//!   configuração da F2.
//!
//! Os erros saem como [`titan_runtime::Erro`], com a mensagem em português
//! que o programa vai mostrar se o erro subir até o `main`.

mod datas;
pub mod idioma;
pub use datas::*;

use titan_runtime::Erro;

/// `tempo.esperar(ms)`: espera `ms` milissegundos sem bloquear a thread.
pub async fn esperar(ms: i64) -> Result<(), Erro> {
    if ms < 0 {
        return Err(Erro::novo(format!(
            "tempo.esperar: o tempo não pode ser negativo ({ms} ms)."
        )));
    }
    tokio::time::sleep(std::time::Duration::from_millis(ms as u64)).await;
    Ok(())
}

/// `tempo.duracao_ms(texto)`: `"250ms"`, `"2s"`, `"1m"` ou `"1h"` em
/// milissegundos. Espaços nas pontas são ignorados; o número é inteiro.
pub fn duracao_ms(texto: &str) -> Result<i64, Erro> {
    let erro = || {
        Erro::novo(format!(
            "tempo.duracao_ms: '{texto}' não é uma duração; use um inteiro seguido de ms, s, m ou h (ex.: \"250ms\", \"2s\")."
        ))
    };
    let t = texto.trim();
    let (numero, fator) = if let Some(n) = t.strip_suffix("ms") {
        (n, 1)
    } else if let Some(n) = t.strip_suffix('s') {
        (n, 1_000)
    } else if let Some(n) = t.strip_suffix('m') {
        (n, 60_000)
    } else if let Some(n) = t.strip_suffix('h') {
        (n, 3_600_000)
    } else {
        return Err(erro());
    };
    let numero: i64 = numero.trim().parse().map_err(|_| erro())?;
    if numero < 0 {
        return Err(erro());
    }
    numero.checked_mul(fator).ok_or_else(erro)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duracao_le_as_quatro_unidades() {
        assert_eq!(duracao_ms("250ms"), Ok(250));
        assert_eq!(duracao_ms(" 2s "), Ok(2_000));
        assert_eq!(duracao_ms("1m"), Ok(60_000));
        assert_eq!(duracao_ms("1h"), Ok(3_600_000));
    }

    #[test]
    fn duracao_invalida_e_erro_em_portugues() {
        for ruim in ["", "abc", "10", "-1s", "1.5s", "99999999999999999h"] {
            let erro = duracao_ms(ruim).unwrap_err();
            assert!(erro.mensagem.contains("não é uma duração"), "{ruim}: {erro}");
        }
    }

    #[test]
    fn esperar_negativo_e_erro_e_zero_volta() {
        let r = titan_runtime::executar(async { (esperar(0).await, esperar(-5).await) });
        assert_eq!(r.0, Ok(()));
        assert!(r.1.unwrap_err().mensagem.contains("não pode ser negativo"));
    }
}
