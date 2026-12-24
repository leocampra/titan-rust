//! Apoio comum aos testes: o dispositivo compartilhado e a comparação
//! CPU × GPU no molde do `assert_gpu_result_equal` do cudf_polars.

#![allow(dead_code)]

use titan_gpu::{Device, TipoErro};

/// Dispositivo padrão, aberto uma vez por binário de teste. `None` quando a
/// máquina não tem OpenCL: os testes de GPU então passam sem rodar.
/// É o mesmo dispositivo do engine, para os kernels compilarem uma vez só.
pub fn device() -> Option<&'static Device> {
    match titan_gpu::engine::dispositivo() {
        Ok(d) => Some(d),
        Err(e) if e.tipo == TipoErro::SemDispositivo => {
            eprintln!("sem dispositivo OpenCL; testes de GPU ignorados");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

use polars::prelude::*;
use titan_gpu::engine::{Motor, coletar, relatorio, zerar_relatorio};

/// Mesma consulta na CPU e na GPU: resultados iguais (floats com tolerância
/// relativa 1e-9, ou 1e-6 em f32; NaN igual a NaN). `na_gpu` diz se a consulta deveria ter
/// rodado na GPU.
pub fn assert_gpu_igual(lf: LazyFrame, na_gpu: bool) {
    let cpu = coletar(lf.clone(), Motor::Cpu).unwrap();
    zerar_relatorio();
    let gpu = coletar(lf, Motor::Gpu).unwrap();
    let r = relatorio();
    assert_eq!(r.na_gpu == 1, na_gpu, "relatório: {r:?}");
    assert_frames_iguais(&cpu, &gpu);
}

/// Como [`assert_gpu_igual`], sem exigir onde a consulta rodou (casos que o
/// otimizador do Polars pode simplificar, como ordenar uma linha só).
pub fn assert_igual(lf: LazyFrame) {
    let cpu = coletar(lf.clone(), Motor::Cpu).unwrap();
    let gpu = coletar(lf, Motor::Gpu).unwrap();
    assert_frames_iguais(&cpu, &gpu);
}

pub fn assert_frames_iguais(cpu: &DataFrame, gpu: &DataFrame) {
    assert_eq!(cpu.schema(), gpu.schema(), "schemas diferentes");
    assert_eq!(cpu.shape(), gpu.shape(), "{cpu}\n{gpu}");
    for (a, b) in cpu.columns().iter().zip(gpu.columns()) {
        let (a, b) = (a.as_materialized_series(), b.as_materialized_series());
        if a.dtype().is_float() {
            // f32: o Polars divide por escalar multiplicando pelo recíproco,
            // o kernel divide de fato; a diferença chega a 1 ulp.
            let tol = if a.dtype() == &DataType::Float32 {
                1e-6
            } else {
                1e-9
            };
            let fa = a.cast(&DataType::Float64).unwrap();
            let fb = b.cast(&DataType::Float64).unwrap();
            for (i, (x, y)) in fa
                .f64()
                .unwrap()
                .iter()
                .zip(fb.f64().unwrap().iter())
                .enumerate()
            {
                match (x, y) {
                    (None, None) => {}
                    (Some(x), Some(y)) => assert!(
                        (x.is_nan() && y.is_nan())
                            || x == y
                            || (x - y).abs() <= tol * x.abs().max(1.0),
                        "{}[{i}]: cpu {x} gpu {y}",
                        a.name()
                    ),
                    _ => panic!("{}[{i}]: cpu {x:?} gpu {y:?}", a.name()),
                }
            }
        } else if !a.equals_missing(b) {
            let primeira = (0..a.len())
                .find(|&i| a.get(i).unwrap() != b.get(i).unwrap())
                .unwrap_or(0);
            panic!(
                "{}: primeira diferença na linha {primeira}: cpu {:?} gpu {:?}",
                a.name(),
                a.get(primeira).unwrap(),
                b.get(primeira).unwrap()
            );
        }
    }
}
