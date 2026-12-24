//! Engine: tradução, execução na GPU e fallback para a CPU (T98).

mod comum;

use comum::assert_gpu_igual;
use polars::prelude::*;
use titan_gpu::engine::{self, Motor, relatorio};

fn dados() -> DataFrame {
    let n = 5000i64;
    df!(
        "i" => (0..n).map(|v| if v % 7 == 0 { None } else { Some(v * 3 - 4000) }).collect::<Vec<_>>(),
        "f" => (0..n).map(|v| if v % 11 == 0 { None } else { Some(v as f64 * 0.37 - 900.0) }).collect::<Vec<_>>(),
        "u" => (0..n).map(|v| v as u32).collect::<Vec<_>>(),
        "b" => (0..n).map(|v| v % 3 == 0).collect::<Vec<_>>(),
        "s" => (0..n).map(|v| format!("t{v}")).collect::<Vec<_>>(),
    )
    .unwrap()
}

#[test]
fn agregacoes_simples_rodam_na_gpu_e_batem_com_a_cpu() {
    if comum::device().is_none() {
        return;
    }
    let lf = dados().lazy();
    assert_gpu_igual(lf.clone().select([col("i").sum()]), true);
    assert_gpu_igual(lf.clone().select([col("f").mean()]), true);
    assert_gpu_igual(
        lf.clone()
            .select([col("i").min().alias("mn"), col("i").max().alias("mx")]),
        true,
    );
    assert_gpu_igual(
        lf.clone().select([
            col("i").sum().alias("soma_i"),
            col("f").sum().alias("soma_f"),
            col("f").min().alias("min_f"),
            col("f").max().alias("max_f"),
            col("u").mean().alias("media_u"),
            col("u").sum().alias("soma_u"),
            col("b").sum().alias("soma_b"),
            col("i").count().alias("cont_i"),
            len(),
        ]),
        true,
    );
    assert_gpu_igual(
        lf.clone()
            .select([col("i").first(), col("f").sum().alias("sf")]),
        false,
    );
}

#[test]
fn consultas_nao_suportadas_caem_para_a_cpu_inteiras() {
    if comum::device().is_none() {
        return;
    }
    let lf = dados().lazy();
    // Mediana ainda não é suportada: a consulta inteira vai para a CPU.
    assert_gpu_igual(
        lf.clone()
            .group_by([col("u")])
            .agg([col("i").median()])
            .sort(["u"], Default::default()),
        false,
    );
    assert!(
        relatorio()
            .ultimo_motivo
            .unwrap()
            .contains("não é suportad")
    );
    // String não é representada na GPU: a execução recusa e a CPU assume.
    assert_gpu_igual(lf.clone().select([col("s").min()]), false);
    // Sem computação: só mover dados não compensa, fica na CPU.
    assert_gpu_igual(lf.clone().select([col("i"), col("f")]), false);
}

#[test]
fn coluna_vazia_e_so_nulos() {
    if comum::device().is_none() {
        return;
    }
    let vazio = df!("x" => Vec::<f64>::new(), "y" => Vec::<i64>::new())
        .unwrap()
        .lazy();
    assert_gpu_igual(
        vazio.select([
            col("x").sum(),
            col("x").mean().alias("media"),
            col("y").min(),
            col("y").max().alias("mx"),
            len(),
        ]),
        true,
    );
    let nulos = df!("x" => &[None::<f64>, None]).unwrap().lazy();
    assert_gpu_igual(
        nulos.select([
            col("x").sum(),
            col("x").mean().alias("m"),
            col("x").max().alias("mx"),
        ]),
        true,
    );
}

#[test]
fn motor_do_ambiente() {
    // Sem a variável o padrão é auto; valores inválidos viram erro em português.
    // (Não mexe no ambiente do processo: só a função de leitura.)
    let m = Motor::do_ambiente();
    assert!(m.is_ok() || m.unwrap_err().contains("TITAN_DATA_ENGINE"));
    let _ = engine::dispositivo();
}
