//! Colunas residentes (T110): a mesma série não é enviada duas vezes.

mod comum;

use polars::prelude::*;
use titan_gpu::Column;
use titan_gpu::residencia::estatisticas;

#[test]
fn mesma_serie_reaproveita_a_copia_do_dispositivo() {
    let Some(dev) = comum::device() else { return };
    let s = Series::new("x".into(), (0..10_000i64).collect::<Vec<_>>());
    let a = Column::de_series(dev, &s).unwrap();
    let (acertos_antes, _, _) = estatisticas();
    let b = Column::de_series(dev, &s).unwrap();
    let (acertos_depois, _, bytes) = estatisticas();
    assert!(
        acertos_depois > acertos_antes,
        "segundo envio devia acertar o cache"
    );
    assert!(bytes >= 80_000);
    // Mesmo buffer do dispositivo, não uma cópia.
    assert!(std::ptr::eq(a.dados(), b.dados()));
    // Uma série diferente (mesmo conteúdo, outra memória) não colide.
    let s2 = Series::new("x".into(), (0..10_000i64).collect::<Vec<_>>());
    let c = Column::de_series(dev, &s2).unwrap();
    assert!(!std::ptr::eq(a.dados(), c.dados()));
    // Fatia da mesma memória com outro offset é outra entrada.
    let fatia = s.slice(10, 100);
    let d = Column::de_series(dev, &fatia).unwrap();
    assert_eq!(d.len(), 100);
    let volta = d.para_series(dev, "x".into()).unwrap();
    assert!(volta.equals(&fatia));
}

#[test]
fn consultas_repetidas_sobre_o_mesmo_dataframe_acertam_o_cache() {
    let Some(_) = comum::device() else { return };
    let df = df!("v" => (0..50_000).map(|i| i as f64).collect::<Vec<_>>()).unwrap();
    let consulta = || {
        titan_gpu::coletar(
            df.clone().lazy().select([col("v").sum()]),
            titan_gpu::Motor::Gpu,
        )
        .unwrap()
    };
    let primeira = consulta();
    let (acertos_antes, _, _) = estatisticas();
    let segunda = consulta();
    let (acertos_depois, _, _) = estatisticas();
    assert!(acertos_depois > acertos_antes);
    assert!(primeira.equals(&segunda));
}
