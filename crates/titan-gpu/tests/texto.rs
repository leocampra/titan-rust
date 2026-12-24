//! Fatia 4 (T111): colunas de texto.

mod comum;

use comum::assert_gpu_igual;
use polars::prelude::*;
use titan_gpu::Column;

fn sem_gpu() -> bool {
    comum::device().is_none()
}

fn tabela(n: usize) -> DataFrame {
    let nomes = ["ação", "", "café", "maçã", "zebra", "a", "ab", "日本"];
    df!(
        "nome" => (0..n).map(|i| if i % 9 == 4 { None } else { Some(nomes[i % nomes.len()]) }).collect::<Vec<_>>(),
        "outro" => (0..n).map(|i| Some(nomes[(i * 3) % nomes.len()])).collect::<Vec<_>>(),
        "v" => (0..n).map(|i| i as i64 * 7 % 101).collect::<Vec<_>>(),
        "id" => (0..n as i64).collect::<Vec<_>>(),
    )
    .unwrap()
}

#[test]
fn ida_e_volta_de_texto() {
    let Some(dev) = comum::device() else { return };
    for n in [0usize, 1, 9, 1000] {
        let df = tabela(n);
        for nome in ["nome", "outro"] {
            let s = df.column(nome).unwrap().as_materialized_series();
            let c = Column::de_series(dev, s).unwrap();
            let volta = c.para_series(dev, s.name().clone()).unwrap();
            assert!(volta.equals_missing(s), "{s:?}\n{volta:?}");
        }
    }
}

#[test]
fn filtro_por_igualdade_e_ordem_lexicografica() {
    if sem_gpu() {
        return;
    }
    let lf = tabela(2000).lazy();
    assert_gpu_igual(lf.clone().filter(col("nome").eq(lit("café"))), true);
    assert_gpu_igual(lf.clone().filter(col("nome").neq(lit(""))), true);
    assert_gpu_igual(lf.clone().filter(col("nome").gt(lit("b"))), true);
    assert_gpu_igual(lf.clone().filter(col("nome").lt_eq(col("outro"))), true);
    assert_gpu_igual(
        lf.clone().select([
            col("nome").eq(col("outro")).alias("igual"),
            col("nome")
                .eq_missing(lit(NULL).cast(DataType::String))
                .alias("nulo"),
            col("nome").is_null().alias("e_nulo"),
            col("outro").gt_eq(lit("maçã")).alias("depois"),
        ]),
        true,
    );
}

#[test]
fn texto_como_carga_em_filtro_sort_e_join() {
    if sem_gpu() {
        return;
    }
    let lf = tabela(3000).lazy();
    assert_gpu_igual(lf.clone().filter(col("v").gt(lit(50))), true);
    assert_gpu_igual(
        lf.clone()
            .sort(
                ["v", "id"],
                SortMultipleOptions::default().with_maintain_order(true),
            )
            .slice(10, 200),
        true,
    );
    let dir = df!("v" => &[0i64, 1, 2, 50], "rotulo" => &["zero", "um", "dois", "cinquenta"])
        .unwrap()
        .lazy();
    assert_gpu_igual(
        lf.clone()
            .join(dir, [col("v")], [col("v")], JoinArgs::new(JoinType::Left))
            .unwrap()
            .sort(
                ["id"],
                SortMultipleOptions::default().with_maintain_order(true),
            ),
        true,
    );
}

#[test]
fn chave_de_texto_ainda_cai_para_a_cpu() {
    if sem_gpu() {
        return;
    }
    let lf = tabela(500).lazy();
    assert_gpu_igual(
        lf.clone().sort(
            ["nome", "id"],
            SortMultipleOptions::default().with_maintain_order(true),
        ),
        false,
    );
    assert_gpu_igual(lf.group_by_stable([col("nome")]).agg([len()]), false);
}
