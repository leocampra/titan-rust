//! Reduções na GPU contra o Polars na CPU (T97).

mod comum;

use polars::prelude::*;
use titan_gpu::Column;
use titan_gpu::ops::reducao::{Valor, estatisticas};

fn perto(a: f64, b: f64, tol: f64) -> bool {
    (a.is_nan() && b.is_nan()) || a == b || (a - b).abs() <= tol * a.abs().max(b.abs()).max(1.0)
}

fn valor_cpu(s: &Series, f: impl Fn(&Series) -> PolarsResult<Scalar>) -> Option<f64> {
    let v = f(s).unwrap();
    let v = v.value();
    if v.is_null() {
        None
    } else {
        Some(v.extract::<f64>().unwrap())
    }
}

fn confere_serie(s: &Series) {
    let dev = comum::device().unwrap();
    let c = Column::de_series(dev, s).unwrap();
    let e = estatisticas(dev, &c).unwrap();
    let tol = if matches!(s.dtype(), DataType::Float32) {
        1e-5
    } else {
        1e-12
    };
    let rotulo = format!("{:?} len={} nulos={}", s.dtype(), s.len(), s.null_count());

    let soma = valor_cpu(s, |s| s.sum_reduce()).unwrap_or(0.0);
    assert!(
        perto(e.soma().como_f64(), soma, tol),
        "soma {rotulo}: {:?} vs {soma}",
        e.soma()
    );
    match (e.media(), valor_cpu(s, |s| s.mean_reduce())) {
        (None, None) => {}
        (Some(g), Some(c)) => assert!(perto(g, c, tol), "média {rotulo}: {g} vs {c}"),
        (g, c) => panic!("média {rotulo}: {g:?} vs {c:?}"),
    }
    for (gpu, cpu, nome) in [
        (
            e.minimo(false, false),
            valor_cpu(s, |s| s.min_reduce()),
            "mín",
        ),
        (
            e.maximo(false, false),
            valor_cpu(s, |s| s.max_reduce()),
            "máx",
        ),
    ] {
        match (gpu, cpu) {
            (None, None) => {}
            (Some(g), Some(c)) => {
                assert!(perto(g.como_f64(), c, 0.0), "{nome} {rotulo}: {g:?} vs {c}")
            }
            (g, c) => panic!("{nome} {rotulo}: {g:?} vs {c:?}"),
        }
    }
    assert_eq!(e.contagem(false), (s.len() - s.null_count()) as u64);
    assert_eq!(e.contagem(true), s.len() as u64);
}

#[test]
fn equivale_ao_polars_em_varios_tamanhos_tipos_e_nulos() {
    if comum::device().is_none() {
        return;
    }
    for len in [0usize, 1, 2, 255, 256, 257, 1000, 65_537, 300_001] {
        for passo_nulo in [0usize, 1, 3, 97] {
            let vals: Vec<Option<i64>> = (0..len as i64)
                .map(|i| {
                    if passo_nulo == 1 || (passo_nulo > 1 && (i as usize).is_multiple_of(passo_nulo)) {
                        None
                    } else {
                        Some((i * 7919) % 20_011 - 10_000)
                    }
                })
                .collect();
            let base = Series::new("x".into(), &vals);
            for dt in [
                DataType::Int64,
                DataType::Int32,
                DataType::UInt32,
                DataType::Float64,
                DataType::Float32,
            ] {
                let s = if dt == DataType::UInt32 {
                    (&base + 10_000).cast(&dt).unwrap()
                } else {
                    base.cast(&dt).unwrap()
                };
                confere_serie(&s);
            }
        }
    }
}

#[test]
fn nan_segue_o_polars() {
    if comum::device().is_none() {
        return;
    }
    confere_serie(&Series::new(
        "f".into(),
        &[Some(1.0f64), Some(f64::NAN), None, Some(-2.0)],
    ));
    confere_serie(&Series::new("f".into(), &[f64::NAN, f64::NAN]));
    let dev = comum::device().unwrap();
    let c = Column::de_series(dev, &Series::new("f".into(), &[1.0f64, f64::NAN])).unwrap();
    let e = estatisticas(dev, &c).unwrap();
    assert!(matches!(e.minimo(true, false), Some(Valor::F(v)) if v.is_nan()));
    assert_eq!(e.minimo(false, false), Some(Valor::F(1.0)));
}

#[test]
fn nulos_propagados_e_bool() {
    let Some(dev) = comum::device() else { return };
    let c = Column::de_series(dev, &Series::new("x".into(), &[Some(3i64), None, Some(1)])).unwrap();
    let e = estatisticas(dev, &c).unwrap();
    assert_eq!(e.minimo(false, true), None);
    assert_eq!(e.minimo(false, false), Some(Valor::I(1)));
    let b = Column::de_series(dev, &Series::new("b".into(), &[true, false, true, true])).unwrap();
    let e = estatisticas(dev, &b).unwrap();
    assert_eq!(e.soma(), Valor::U(3));
    assert_eq!(e.maximo(false, false), Some(Valor::U(1)));
}

#[test]
fn soma_de_inteiros_faz_wrap_em_64_bits() {
    let Some(dev) = comum::device() else { return };
    let s = Series::new("x".into(), &[i64::MAX, 1]);
    let e = estatisticas(dev, &Column::de_series(dev, &s).unwrap()).unwrap();
    assert_eq!(e.soma(), Valor::I(i64::MIN));
}
