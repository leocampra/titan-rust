//! Fatia 3: group_by, join e unique, comparados com o Polars na CPU.

mod comum;

use comum::assert_gpu_igual;
use polars::prelude::*;

fn sem_gpu() -> bool {
    comum::device().is_none()
}

fn vendas(n: i64) -> DataFrame {
    df!(
        "loja" => (0..n).map(|v| if v % 17 == 5 { None } else { Some(v % 7) }).collect::<Vec<_>>(),
        "cat" => (0..n).map(|v| (v * 3 % 4) as i32).collect::<Vec<_>>(),
        "preco" => (0..n).map(|v| match v % 11 {
            0 => None,
            3 => Some(f64::NAN),
            _ => Some((v % 97) as f64 * 1.25 - 30.0),
        }).collect::<Vec<_>>(),
        "qtd" => (0..n).map(|v| if v % 6 == 0 { None } else { Some((v * 13) % 50 - 10) }).collect::<Vec<_>>(),
        "chave_f" => (0..n).map(|v| match v % 5 {
            0 => f64::NAN,
            1 => -0.0,
            2 => 0.0,
            _ => (v % 3) as f64,
        }).collect::<Vec<_>>(),
        "id" => (0..n).collect::<Vec<_>>(),
    )
    .unwrap()
}

fn por(cols: &[&str]) -> SortMultipleOptions {
    SortMultipleOptions::default()
        .with_maintain_order(true)
        .with_nulls_last(false)
        .with_order_descending(false)
        .with_multithreaded(cols.len() > 100)
}

#[test]
fn group_by_com_varias_agregacoes() {
    if sem_gpu() {
        return;
    }
    let lf = vendas(5000).lazy();
    let aggs = [
        col("preco").sum().alias("soma"),
        col("preco").mean().alias("media"),
        col("qtd").min().alias("min_q"),
        col("qtd").max().alias("max_q"),
        col("preco").max().alias("max_p"),
        col("qtd").count().alias("n_q"),
        len().alias("n"),
        col("qtd").sum().alias("soma_q"),
        col("qtd").mean().alias("media_q"),
        (col("qtd") * lit(2)).sum().alias("soma_2q"),
        col("id").first().alias("primeiro"),
        col("qtd").last().alias("ultimo"),
    ];
    assert_gpu_igual(
        lf.clone()
            .group_by([col("loja")])
            .agg(aggs.clone())
            .sort(["loja"], por(&["loja"])),
        true,
    );
    assert_gpu_igual(
        lf.clone()
            .group_by([col("loja"), col("cat")])
            .agg(aggs.clone())
            .sort(["loja", "cat"], por(&["loja", "cat"])),
        true,
    );
    // Ordem de aparição.
    assert_gpu_igual(
        lf.clone().group_by_stable([col("cat")]).agg(aggs.clone()),
        true,
    );
    assert_gpu_igual(lf.clone().group_by_stable([col("loja")]).agg(aggs), true);
}

#[test]
fn group_by_chave_float_com_nan_e_zero_negativo() {
    if sem_gpu() {
        return;
    }
    let lf = vendas(1000).lazy();
    assert_gpu_igual(
        lf.group_by_stable([col("chave_f")])
            .agg([len().alias("n"), col("id").first().alias("primeiro")]),
        true,
    );
}

#[test]
fn group_by_depois_de_filtro_e_expressao_na_chave() {
    if sem_gpu() {
        return;
    }
    let lf = vendas(3000).lazy();
    assert_gpu_igual(
        lf.filter(col("qtd").gt(lit(0)))
            .group_by_stable([(col("id") % lit(10)).alias("faixa")])
            .agg([col("qtd").sum().alias("soma"), len().alias("n")]),
        true,
    );
}

fn clientes() -> DataFrame {
    df!(
        "loja" => &[Some(0i64), Some(1), Some(2), Some(2), None, Some(9)],
        "cidade" => &[10i32, 11, 12, 13, 14, 15],
        "peso" => &[Some(0.5f64), None, Some(1.5), Some(2.5), Some(3.5), Some(4.5)],
    )
    .unwrap()
}

#[test]
fn inner_e_left_join_com_duplicatas_e_nulos() {
    if sem_gpu() {
        return;
    }
    let esq = vendas(400).lazy();
    let dir = clientes().lazy();
    let ordem = ["id", "cidade"];
    for how in [JoinType::Inner, JoinType::Left] {
        assert_gpu_igual(
            esq.clone()
                .join(
                    dir.clone(),
                    [col("loja")],
                    [col("loja")],
                    JoinArgs::new(how.clone()),
                )
                .unwrap()
                .sort(ordem, por(&ordem)),
            true,
        );
    }
    // Duas chaves e nomes repetidos (sufixo _right).
    let dir2 = df!(
        "loja" => &[0i64, 1, 1, 3],
        "cat" => &[0i32, 3, 3, 2],
        "preco" => &[100.0f64, 200.0, 300.0, 400.0],
    )
    .unwrap()
    .lazy();
    let ordem = ["id", "preco_right"];
    for how in [JoinType::Inner, JoinType::Left] {
        assert_gpu_igual(
            esq.clone()
                .join(
                    dir2.clone(),
                    [col("loja"), col("cat")],
                    [col("loja"), col("cat")],
                    JoinArgs::new(how.clone()),
                )
                .unwrap()
                .sort(ordem, por(&ordem)),
            true,
        );
    }
}

#[test]
fn join_com_nulos_iguais() {
    if sem_gpu() {
        return;
    }
    let esq = vendas(100).lazy();
    let dir = clientes().lazy();
    let mut args = JoinArgs::new(JoinType::Inner);
    args.nulls_equal = true;
    let ordem = ["id", "cidade"];
    assert_gpu_igual(
        esq.join(dir, [col("loja")], [col("loja")], args)
            .unwrap()
            .sort(ordem, por(&ordem)),
        true,
    );
}

#[test]
fn unique_mantendo_primeira_ultima_e_nenhuma() {
    if sem_gpu() {
        return;
    }
    let lf = vendas(2000).lazy();
    for keep in [
        UniqueKeepStrategy::First,
        UniqueKeepStrategy::Last,
        UniqueKeepStrategy::None,
    ] {
        assert_gpu_igual(
            lf.clone().unique_stable(Some(cols(["loja", "cat"])), keep),
            true,
        );
    }
    assert_gpu_igual(
        lf.clone()
            .select([col("loja"), col("cat")])
            .unique_stable(None, UniqueKeepStrategy::First),
        true,
    );
}
