//! Feature `gpu` (T99): as agregações do contrato `data.*` dão o mesmo
//! resultado na CPU e na GPU, e os casos de erro continuam iguais.
//! Rodam no dispositivo OpenCL padrão; sem nenhum, só conferem a CPU.

#![cfg(feature = "gpu")]

use polars::prelude::*;
use titan_data::gpu::{Agregacao, Motor, agregar};

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/vendas.csv");

fn tem_gpu() -> bool {
    titan_gpu::engine::dispositivo().is_ok()
}

fn cpu(df: &DataFrame, nome: &str, ag: Agregacao) -> Option<f64> {
    let s = df.column(nome).unwrap().as_materialized_series();
    let v = match ag {
        Agregacao::Soma => s.sum_reduce().unwrap(),
        Agregacao::Media => s.mean_reduce().unwrap(),
        Agregacao::Minimo => s.min_reduce().unwrap(),
        Agregacao::Maximo => s.max_reduce().unwrap(),
    };
    let v = v.value();
    if v.is_null() { None } else { v.extract::<f64>() }
}

#[test]
fn api_publica_usa_a_gpu_e_mantem_os_valores() {
    if !tem_gpu() {
        return;
    }
    titan_gpu::engine::zerar_relatorio();
    let mut df = titan_data::read_csv(FIXTURE);
    assert_eq!(titan_data::soma(&mut df, "valor"), 35.0);
    assert!((titan_data::media(&mut df, "valor") - 11.666666666666666).abs() < 1e-12);
    assert_eq!(titan_data::minimo(&mut df, "preco"), 1.5);
    assert_eq!(titan_data::maximo(&mut df, "preco"), 3.0);
    assert_eq!(titan_gpu::engine::relatorio().na_gpu, 4);
}

#[test]
fn erros_continuam_em_portugues_e_iguais() {
    let mut df = titan_data::read_csv(FIXTURE);
    let erro = titan_data::soma_checked(&mut df, "coluna_fantasma").unwrap_err();
    assert!(erro.contains("coluna_fantasma"), "{erro}");
    let erro = titan_data::soma_checked(&mut df, "cidade").unwrap_err();
    assert!(erro.contains("cidade"), "{erro}");
}

#[test]
fn equivalencia_cpu_gpu_com_nulos_e_tipos() {
    if !tem_gpu() {
        return;
    }
    let n = 20_000i64;
    let df = df!(
        "i64" => (0..n).map(|v| if v % 9 == 0 { None } else { Some(v * 13 % 7919 - 4000) }).collect::<Vec<_>>(),
        "i32" => (0..n).map(|v| (v % 1000) as i32 - 500).collect::<Vec<_>>(),
        "u32" => (0..n).map(|v| (v * 7 % 997) as u32).collect::<Vec<_>>(),
        "f64" => (0..n).map(|v| if v % 5 == 0 { None } else { Some(v as f64 * 0.013 - 77.0) }).collect::<Vec<_>>(),
        "f32" => (0..n).map(|v| v as f32 * 0.5).collect::<Vec<_>>(),
    )
    .unwrap();
    for nome in ["i64", "i32", "u32", "f64", "f32"] {
        for ag in [Agregacao::Soma, Agregacao::Media, Agregacao::Minimo, Agregacao::Maximo] {
            titan_gpu::engine::zerar_relatorio();
            let g = agregar(&df, nome, ag, Motor::Gpu).unwrap();
            assert_eq!(titan_gpu::engine::relatorio().na_gpu, 1, "{nome} {ag:?}");
            let c = cpu(&df, nome, ag);
            let tol = if nome == "f32" { 1e-6 } else { 1e-12 };
            match (g, c) {
                (Some(g), Some(c)) => assert!(
                    (g - c).abs() <= tol * c.abs().max(1.0),
                    "{nome} {ag:?}: gpu {g} cpu {c}"
                ),
                (g, c) => panic!("{nome} {ag:?}: gpu {g:?} cpu {c:?}"),
            }
        }
    }
}

#[test]
fn bordas_devolvem_a_decisao_para_a_cpu() {
    if !tem_gpu() {
        return;
    }
    let df = df!(
        "vazia" => Vec::<f64>::new(),
    )
    .unwrap();
    // Média de coluna vazia é nula: a GPU não responde, a CPU decide.
    assert_eq!(agregar(&df, "vazia", Agregacao::Media, Motor::Gpu).unwrap(), None);
    // Soma de vazia é 0 (Polars): a GPU responde.
    assert_eq!(agregar(&df, "vazia", Agregacao::Soma, Motor::Gpu).unwrap(), Some(0.0));
    // Coluna inexistente, string e motor CPU: nunca respondem.
    let df = df!("s" => &["a"]).unwrap();
    assert_eq!(agregar(&df, "nada", Agregacao::Soma, Motor::Gpu).unwrap(), None);
    assert_eq!(agregar(&df, "s", Agregacao::Soma, Motor::Gpu).unwrap(), None);
    assert_eq!(agregar(&df, "s", Agregacao::Soma, Motor::Cpu).unwrap(), None);
}
