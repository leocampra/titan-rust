//! Agregações pelo executor de GPU (`titan-gpu`, feature `gpu`).
//!
//! O caminho da GPU só **responde** quando consegue: devolve `Ok(Some(v))`
//! com o valor, `Ok(None)` para "deixa com a CPU" (coluna não numérica,
//! resultado nulo, consulta não suportada) e `Err` apenas quando o usuário
//! exigiu a GPU (`TITAN_DATA_ENGINE=gpu`) e ela falhou. Assim os casos de
//! erro e de borda seguem pelo código da CPU, com as mesmas mensagens de
//! sempre: o contrato `data.*` não muda (ADR 0015).

use polars::prelude::*;
pub use titan_gpu::Motor;

/// As quatro agregações do contrato `data.*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agregacao {
    Soma,
    Media,
    Minimo,
    Maximo,
}

/// Motor escolhido por `TITAN_DATA_ENGINE`.
pub fn motor() -> Result<Motor, String> {
    Motor::do_ambiente()
}

/// Agrega `nome` de `df` pelo `motor`. Veja o módulo para o significado de
/// cada resultado.
pub fn agregar(
    df: &DataFrame,
    nome: &str,
    agregacao: Agregacao,
    motor: Motor,
) -> Result<Option<f64>, String> {
    if motor == Motor::Cpu {
        return Ok(None);
    }
    let Ok(coluna) = df.column(nome) else {
        return Ok(None);
    };
    if !coluna.dtype().is_primitive_numeric() {
        return Ok(None);
    }
    let c = col(nome);
    let expr = match agregacao {
        Agregacao::Soma => c.sum(),
        Agregacao::Media => c.mean(),
        Agregacao::Minimo => c.min(),
        Agregacao::Maximo => c.max(),
    };
    let lf = df.clone().lazy().select([expr]);
    match titan_gpu::coletar(lf, motor) {
        Ok(resultado) => {
            let valor = resultado
                .column(nome)
                .ok()
                .and_then(|c| c.get(0).ok())
                .filter(|v| !v.is_null())
                .and_then(|v| v.extract::<f64>());
            Ok(valor)
        },
        Err(_) if motor == Motor::Auto => Ok(None),
        Err(e) => Err(format!(
            "falha ao executar na GPU (TITAN_DATA_ENGINE=gpu): {}",
            texto_do_erro(&e)
        )),
    }
}

fn texto_do_erro(e: &PolarsError) -> String {
    match e {
        PolarsError::ComputeError(msg) => msg.to_string(),
        outro => outro.to_string(),
    }
}
