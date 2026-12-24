//! Ida e volta CPU → GPU → CPU das colunas (T96).

mod comum;

use polars::prelude::*;
use titan_gpu::{Column, DType, Ordenacao, Table};

fn ida_e_volta(serie: &Series) -> Series {
    let dev = comum::device().unwrap();
    let coluna = Column::de_series(dev, serie).unwrap();
    assert_eq!(coluna.len(), serie.len());
    assert_eq!(coluna.nulos(), serie.null_count());
    coluna.para_series(dev, serie.name().clone()).unwrap()
}

fn confere(serie: Series) {
    let volta = ida_e_volta(&serie);
    assert_eq!(volta.dtype(), serie.dtype());
    assert!(volta.equals_missing(&serie), "{serie:?}\n!=\n{volta:?}");
}

#[test]
fn todos_os_tipos_numericos_com_e_sem_nulos() {
    if comum::device().is_none() {
        return;
    }
    for len in [0usize, 1, 7, 8, 9, 1000, 4099] {
        let ints: Vec<Option<i64>> = (0..len as i64)
            .map(|i| if i % 3 == 1 { None } else { Some(i * 7 - 500) })
            .collect();
        let sem_nulos: Vec<i64> = (0..len as i64).map(|i| i - 3).collect();
        let base = Series::new("x".into(), &ints);
        confere(base.clone());
        confere(Series::new("y".into(), &sem_nulos));
        // Int8/Int16/UInt8/UInt16 exigem features `dtype-*` do Polars que o
        // titan-data não liga.
        for dt in [
            DataType::Int32,
            DataType::UInt32,
            DataType::UInt64,
            DataType::Float32,
            DataType::Float64,
        ] {
            let s = base.cast(&dt).unwrap();
            confere(s);
        }
        let bools: Vec<Option<bool>> = (0..len)
            .map(|i| if i % 5 == 0 { None } else { Some(i % 2 == 0) })
            .collect();
        confere(Series::new("b".into(), &bools));
    }
}

#[test]
fn coluna_fatiada_com_mascara_desalinhada() {
    if comum::device().is_none() {
        return;
    }
    let valores: Vec<Option<i32>> = (0..100)
        .map(|i| if i % 4 == 0 { None } else { Some(i) })
        .collect();
    let serie = Series::new("x".into(), &valores);
    for (offset, len) in [(3, 50), (1, 1), (13, 0), (5, 95)] {
        confere(serie.slice(offset, len));
    }
}

#[test]
fn multiplos_chunks_e_flag_de_ordenacao() {
    if comum::device().is_none() {
        return;
    }
    let mut a = Series::new("x".into(), &[1.5f64, 2.5]);
    a.append(&Series::new("x".into(), &[Some(3.5f64), None]))
        .unwrap();
    assert!(a.n_chunks() > 1);
    confere(a);

    let mut ordenada = Series::new("o".into(), &[1i32, 2, 3]);
    ordenada.set_sorted_flag(polars::series::IsSorted::Ascending);
    let dev = comum::device().unwrap();
    let c = Column::de_series(dev, &ordenada).unwrap();
    assert_eq!(c.ordenacao(), Ordenacao::Crescente);
    assert_eq!(c.dtype(), DType::I32);
}

#[test]
fn tipo_nao_representado_e_nao_suportado() {
    let Some(dev) = comum::device() else { return };
    let s = Series::new_null("s".into(), 2);
    let erro = Column::de_series(dev, &s).unwrap_err();
    assert_eq!(erro.tipo, titan_gpu::TipoErro::NaoSuportado);
    assert!(erro.to_string().contains("'s'"));
}

#[test]
fn tabela_ida_e_volta() {
    let Some(dev) = comum::device() else { return };
    let df = df!(
        "a" => &[1i64, 2, 3],
        "b" => &[Some(1.0f64), None, Some(3.0)],
        "c" => &[true, false, true],
    )
    .unwrap();
    let t = Table::de_dataframe(dev, &df, None).unwrap();
    assert_eq!(t.altura(), 3);
    let volta = t.para_dataframe(dev).unwrap();
    assert!(volta.equals_missing(&df));
    let so_b = Table::de_dataframe(dev, &df, Some(&["b".into()])).unwrap();
    assert_eq!(so_b.colunas.len(), 1);
}
