//! O executor: recebe o plano otimizado do Polars e roda na GPU a parte que
//! sabe executar (o `cudf_polars` em Rust).
//!
//! O gancho é `LazyFrame::_collect_post_opt`, chamado logo antes da execução
//! física. O tradutor ([`traduz`]) tenta converter o plano **inteiro** a
//! partir da raiz; se algum nó ou expressão não é suportado, nada muda e a
//! consulta roda na CPU, sem resultado parcial (como o `callback.py` do
//! cudf_polars). Se a tradução dá certo, o plano é executado na GPU
//! ([`executa`]) e a raiz é trocada por um `DataFrameScan` com o resultado.

mod executa;
mod traduz;

use std::cell::RefCell;
use std::sync::{Arc, OnceLock};

use polars::prelude::{DataFrame, LazyFrame, PolarsResult, polars_err};
use polars_plan::plans::IR;

use crate::device::{Device, ErroGpu, TipoErro};

/// Onde as consultas rodam (`TITAN_DATA_ENGINE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motor {
    /// Sempre CPU (Polars).
    Cpu,
    /// GPU obrigatória: sem dispositivo, ou com falha da GPU, é erro. Consultas
    /// que o tradutor não suporta continuam caindo para a CPU.
    Gpu,
    /// GPU quando houver dispositivo e a consulta for suportada; senão CPU.
    Auto,
}

impl Motor {
    /// Lê `TITAN_DATA_ENGINE` (`cpu`, `gpu` ou `auto`; padrão `auto`).
    pub fn do_ambiente() -> Result<Motor, String> {
        match std::env::var("TITAN_DATA_ENGINE") {
            Err(_) => Ok(Motor::Auto),
            Ok(v) => match v.trim().to_ascii_lowercase().as_str() {
                "" | "auto" => Ok(Motor::Auto),
                "cpu" => Ok(Motor::Cpu),
                "gpu" => Ok(Motor::Gpu),
                outro => Err(format!(
                    "TITAN_DATA_ENGINE='{outro}' é inválido; use cpu, gpu ou auto"
                )),
            },
        }
    }
}

/// O que aconteceu com a última consulta desta thread (para testes e
/// diagnóstico com `TITAN_DATA_GPU_DEBUG=1`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Relatorio {
    /// Consultas executadas na GPU nesta thread.
    pub na_gpu: u64,
    /// Consultas que caíram para a CPU nesta thread.
    pub na_cpu: u64,
    /// Por que a última consulta caiu para a CPU.
    pub ultimo_motivo: Option<String>,
}

thread_local! {
    static RELATORIO: RefCell<Relatorio> = RefCell::new(Relatorio::default());
}

/// Cópia do relatório desta thread.
pub fn relatorio() -> Relatorio {
    RELATORIO.with(|r| r.borrow().clone())
}

/// Zera o relatório desta thread.
pub fn zerar_relatorio() {
    RELATORIO.with(|r| *r.borrow_mut() = Relatorio::default());
}

fn registrar_cpu(motivo: String) {
    if debug() {
        eprintln!("titan-gpu: consulta na CPU: {motivo}");
    }
    RELATORIO.with(|r| {
        let mut r = r.borrow_mut();
        r.na_cpu += 1;
        r.ultimo_motivo = Some(motivo);
    });
}

fn registrar_gpu() {
    RELATORIO.with(|r| r.borrow_mut().na_gpu += 1);
}

fn debug() -> bool {
    std::env::var("TITAN_DATA_GPU_DEBUG").is_ok_and(|v| v == "1")
}

/// Dispositivo do processo, aberto na primeira consulta. `TITAN_GPU_DEVICE`
/// escolhe pelo índice da lista de dispositivos.
pub fn dispositivo() -> Result<&'static Device, ErroGpu> {
    static DEV: OnceLock<Result<Device, ErroGpu>> = OnceLock::new();
    DEV.get_or_init(|| {
        let indice = match std::env::var("TITAN_GPU_DEVICE") {
            Ok(v) => Some(v.trim().parse::<usize>().map_err(|_| {
                ErroGpu::novo(
                    TipoErro::ArgumentoInvalido,
                    format!("TITAN_GPU_DEVICE='{v}' não é um índice"),
                )
            })?),
            Err(_) => None,
        };
        Device::novo(indice)
    })
    .as_ref()
    .map_err(Clone::clone)
}

/// Executa `lf` no `motor` dado. Erros saem como `PolarsError` para o
/// chamador traduzir como faz com os da CPU.
pub fn coletar(lf: LazyFrame, motor: Motor) -> PolarsResult<DataFrame> {
    if motor == Motor::Cpu {
        return lf.collect();
    }
    let dev = match dispositivo() {
        Ok(d) => d,
        Err(e) if motor == Motor::Auto => {
            registrar_cpu(e.to_string());
            return lf.collect();
        }
        Err(e) => return Err(polars_err!(ComputeError: "{e}")),
    };
    let mut falha_gpu: Option<ErroGpu> = None;
    let resultado = lf._collect_post_opt(|raiz, lp, ex| {
        if debug() {
            eprintln!(
                "titan-gpu: plano otimizado:\n{}",
                polars_plan::plans::IRPlanRef {
                    lp_top: raiz,
                    lp_arena: lp,
                    expr_arena: ex
                }
                .display()
            );
        }
        let plano = match traduz::traduzir(raiz, lp, ex) {
            Ok(p) => p,
            Err(motivo) => {
                registrar_cpu(motivo);
                return Ok(());
            }
        };
        match executa::executar(dev, &plano) {
            Ok(df) => {
                let schema = df.schema().clone();
                lp.replace(
                    raiz,
                    IR::DataFrameScan {
                        df: Arc::new(df),
                        schema,
                        output_schema: None,
                    },
                );
                registrar_gpu();
                Ok(())
            }
            Err(e) if motor == Motor::Auto || e.tipo == TipoErro::NaoSuportado => {
                registrar_cpu(e.to_string());
                Ok(())
            }
            Err(e) => {
                let msg = e.to_string();
                falha_gpu = Some(e);
                Err(polars_err!(ComputeError: "{msg}"))
            }
        }
    });
    if let Some(e) = falha_gpu {
        return Err(polars_err!(ComputeError: "{e}"));
    }
    resultado
}
