//! Fatia 2: expressões por linha, filtro, with_columns, slice e sort,
//! sempre comparados com o Polars na CPU.

mod comum;

use comum::{assert_gpu_igual, assert_igual};
use polars::prelude::*;

fn dados(n: i64) -> DataFrame {
    df!(
        "a" => (0..n).map(|v| if v % 7 == 3 { None } else { Some((v * 37) % 201 - 100) }).collect::<Vec<_>>(),
        "b" => (0..n).map(|v| if v % 5 == 1 { None } else { Some((v * 11) % 13 - 6) }).collect::<Vec<_>>(),
        "x" => (0..n).map(|v| match v % 9 {
            0 => None,
            4 => Some(f64::NAN),
            _ => Some((v as f64) * 0.75 - 40.0),
        }).collect::<Vec<_>>(),
        "y" => (0..n).map(|v| (v as f64).sin() * 10.0).collect::<Vec<_>>(),
        "i32" => (0..n).map(|v| (v % 300) as i32 - 150).collect::<Vec<_>>(),
        "u" => (0..n).map(|v| (v * 3 % 1000) as u32).collect::<Vec<_>>(),
        "f32" => (0..n).map(|v| v as f32 * 0.25 - 10.0).collect::<Vec<_>>(),
        "ok" => (0..n).map(|v| if v % 4 == 0 { None } else { Some(v % 3 == 0) }).collect::<Vec<_>>(),
        "id" => (0..n).collect::<Vec<_>>(),
    )
    .unwrap()
}

fn sem_gpu() -> bool {
    comum::device().is_none()
}

#[test]
fn aritmetica_com_nulos_wrap_e_divisao_por_zero() {
    if sem_gpu() {
        return;
    }
    let lf = dados(3000).lazy();
    assert_gpu_igual(
        lf.clone().select([
            (col("a") + col("b")).alias("soma"),
            (col("a") - col("b") * lit(3)).alias("sub"),
            (col("a") * col("a")).alias("mul"),
            (col("a") / col("b")).alias("div_real"),
            col("a").floor_div(col("b")).alias("div_piso"),
            (col("a") % col("b")).alias("resto"),
            (col("x") * lit(2.5) - col("y")).alias("float"),
            col("x").floor_div(col("y")).alias("fdiv"),
            (col("x") % lit(3.0)).alias("fmod"),
            (col("i32") + lit(1)).alias("i32_mais"),
            (col("u") * lit(7u32)).alias("u_vezes"),
            (col("f32") / lit(3.0f32)).alias("f32_div"),
            (-col("a")).alias("neg"),
        ]),
        true,
    );
    // Wrap em i64: MAX + 1 = MIN.
    let extremos = df!("m" => &[i64::MAX, i64::MIN, -1, 0]).unwrap().lazy();
    assert_gpu_igual(
        extremos.select([
            (col("m") + lit(1i64)).alias("mais"),
            (col("m") * lit(2i64)).alias("vezes"),
            col("m").floor_div(lit(-1i64)).alias("div_menos_um"),
            (col("m") % lit(-1i64)).alias("resto_menos_um"),
        ]),
        true,
    );
}

#[test]
fn comparacoes_logica_de_kleene_e_ordem_total_de_float() {
    if sem_gpu() {
        return;
    }
    let lf = dados(2500).lazy();
    assert_gpu_igual(
        lf.clone().select([
            col("a").gt(col("b")).alias("gt"),
            col("a").lt_eq(lit(0)).alias("le"),
            col("a").eq(col("b")).alias("eq"),
            col("a").eq_missing(col("b")).alias("eq_missing"),
            col("a").neq_missing(col("b")).alias("ne_missing"),
            col("x").gt(lit(0.0)).alias("x_gt"),
            col("x").eq(col("x")).alias("nan_eq_nan"),
            col("x").lt(col("y")).alias("x_lt_y"),
            col("ok").and(col("a").gt(lit(0))).alias("e"),
            col("ok").or(col("b").lt(lit(0))).alias("ou"),
            col("ok").not().alias("nao"),
            col("ok").xor(lit(true)).alias("xou"),
            col("a").is_null().alias("nulo"),
            col("x").is_not_null().alias("nao_nulo"),
            col("x").is_nan().alias("nan"),
            col("x").is_finite().alias("finito"),
        ]),
        true,
    );
}

#[test]
fn cast_e_when_then_otherwise() {
    if sem_gpu() {
        return;
    }
    let lf = dados(2000).lazy();
    assert_gpu_igual(
        lf.clone().select([
            col("a").cast(DataType::Float64).alias("a_f"),
            col("a").cast(DataType::Int32).alias("a_i32"),
            col("y").cast(DataType::Int64).alias("y_i"),
            col("i32").cast(DataType::Int64).alias("i32_i64"),
            col("ok").cast(DataType::Int64).alias("ok_i"),
            col("a").cast(DataType::Boolean).alias("a_b"),
            col("f32").cast(DataType::Float64).alias("f32_f64"),
            when(col("a").gt(lit(0)))
                .then(col("a"))
                .otherwise(col("b"))
                .alias("quando"),
            when(col("ok"))
                .then(lit(1.5))
                .otherwise(col("x"))
                .alias("quando_f"),
        ]),
        true,
    );
}

#[test]
fn cast_estrito_sem_overflow_roda_na_gpu() {
    if sem_gpu() {
        return;
    }
    let lf = dados(500).lazy();
    assert_gpu_igual(
        lf.select([
            col("u").strict_cast(DataType::Int64).alias("u_i64"),
            col("i32").strict_cast(DataType::Int64).alias("i_i64"),
            (col("a").cast(DataType::Float64) / lit(2.0)).alias("metade"),
        ]),
        true,
    );
}

#[test]
fn filtro_with_columns_e_agregacao_de_expressao() {
    if sem_gpu() {
        return;
    }
    let lf = dados(10_000).lazy();
    assert_gpu_igual(lf.clone().filter(col("a").gt(lit(10))), true);
    assert_gpu_igual(
        lf.clone().filter(col("ok").and(col("x").is_not_nan())),
        true,
    );
    assert_gpu_igual(lf.clone().filter(col("a").gt(lit(1000))), true);
    assert_gpu_igual(
        lf.clone().with_columns([
            (col("a") * lit(2)).alias("dobro"),
            (col("x") + col("y")).alias("x"),
        ]),
        true,
    );
    assert_gpu_igual(
        lf.clone().filter(col("b").is_not_null()).select([
            (col("a") * col("b")).sum().alias("soma_prod"),
            col("x").mean().alias("media_x"),
            (col("y") * lit(2.0)).max().alias("max_2y"),
            col("a").count().alias("n"),
            len(),
        ]),
        true,
    );
}

#[test]
fn slice_head_tail() {
    if sem_gpu() {
        return;
    }
    let lf = dados(1000)
        .lazy()
        .with_columns([(col("a") + lit(1)).alias("a1")]);
    assert_gpu_igual(lf.clone().slice(10, 37), true);
    assert_gpu_igual(lf.clone().slice(-50, 20), true);
    assert_gpu_igual(lf.clone().slice(990, 100), true);
    assert_gpu_igual(lf.clone().tail(3), true);
}

#[test]
fn ordenacao_por_varias_chaves_com_nulos_e_nan() {
    if sem_gpu() {
        return;
    }
    let lf = dados(4000).lazy();
    let estavel = |desc: Vec<bool>, nulls_last: Vec<bool>| {
        SortMultipleOptions::default()
            .with_order_descending_multi(desc)
            .with_nulls_last_multi(nulls_last)
            .with_maintain_order(true)
    };
    // `id` como última chave torna a ordem única, comparável com a CPU.
    for (desc, nulls) in [
        (vec![false, false], vec![false, false]),
        (vec![true, false], vec![true, false]),
        (vec![false, true], vec![true, true]),
    ] {
        assert_gpu_igual(
            lf.clone()
                .filter(col("x").gt(lit(-1000.0)).or(col("x").is_null()))
                .sort(["a", "id"], estavel(desc.clone(), nulls.clone())),
            true,
        );
        assert_gpu_igual(
            lf.clone()
                .sort(["x", "id"], estavel(desc.clone(), nulls.clone())),
            true,
        );
        assert_gpu_igual(
            lf.clone()
                .sort(["f32", "id"], estavel(desc.clone(), nulls.clone())),
            true,
        );
        assert_gpu_igual(
            lf.clone().sort(
                ["ok", "u", "id"],
                estavel(vec![desc[0], desc[1], false], vec![nulls[0]; 3]),
            ),
            true,
        );
    }
    // top-k: sort + head vira slice dentro do Sort.
    assert_gpu_igual(
        lf.clone()
            .sort(
                ["y"],
                SortMultipleOptions::default().with_maintain_order(true),
            )
            .limit(25),
        true,
    );
}

#[test]
fn colunas_vazias_e_unica_linha() {
    if sem_gpu() {
        return;
    }
    let vazio = dados(0).lazy();
    assert_igual(vazio.clone().filter(col("a").gt(lit(0))));
    assert_igual(vazio.select([(col("a") + lit(1)).alias("a1")]));
    let um = dados(1).lazy();
    assert_igual(um.clone().sort(["a"], Default::default()));
    assert_igual(um.filter(col("id").eq(lit(0))));
}

#[test]
fn cast_estrito_com_overflow_cai_para_a_cpu_e_da_o_erro_dela() {
    if sem_gpu() {
        return;
    }
    let lf = dados(500)
        .lazy()
        .select([col("a").strict_cast(DataType::UInt32)]);
    titan_gpu::engine::zerar_relatorio();
    let erro = titan_gpu::coletar(lf, titan_gpu::Motor::Gpu).unwrap_err();
    assert!(
        erro.to_string()
            .contains("conversion from `i64` to `u32` failed"),
        "{erro}"
    );
    let r = titan_gpu::engine::relatorio();
    assert_eq!(r.na_gpu, 0);
    assert!(r.ultimo_motivo.unwrap().contains("cast estrito"));
}
