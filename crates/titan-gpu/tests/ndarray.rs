//! Fatia 4 (T112): arrays numéricos estilo NumPy, contra referência no host.

mod comum;

use polars::prelude::NamedFrom;
use titan_gpu::expr::{Op, Unaria};
use titan_gpu::ndarray::Array;

fn perto(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

#[test]
fn elemento_a_elemento_com_promocao() {
    let Some(dev) = comum::device() else { return };
    let x: Vec<f64> = (0..1000).map(|i| i as f64 * 0.5 - 100.0).collect();
    let y: Vec<i32> = (0..1000).map(|i| (i % 17) - 8).collect();
    let a = Array::vetor(dev, &x).unwrap();
    let b = Array::vetor(dev, &y).unwrap();
    let soma = a.somar(dev, &b).unwrap();
    assert_eq!(soma.dtype(), titan_gpu::DType::F64);
    let v: Vec<f64> = soma.para_vec(dev).unwrap();
    for i in 0..1000 {
        assert!(perto(v[i], x[i] + y[i] as f64));
    }
    let prod: Vec<i32> = b.multiplicar(dev, &b).unwrap().para_vec(dev).unwrap();
    assert_eq!(prod, y.iter().map(|v| v * v).collect::<Vec<_>>());
    let div: Vec<f64> = b
        .dividir(dev, &b.escalar(dev, Op::Soma, 100.0).unwrap())
        .unwrap()
        .para_vec(dev)
        .unwrap();
    for i in 0..1000 {
        assert!(perto(div[i], y[i] as f64 / (y[i] + 100) as f64));
    }
    let raiz: Vec<f64> = a
        .escalar(dev, Op::Soma, 200.0)
        .unwrap()
        .unaria(dev, Unaria::Raiz)
        .unwrap()
        .para_vec(dev)
        .unwrap();
    for i in 0..1000 {
        assert!(perto(raiz[i], (x[i] + 200.0).sqrt()));
    }
    let cos: Vec<f64> = a.unaria(dev, Unaria::Cos).unwrap().para_vec(dev).unwrap();
    assert!(perto(cos[10], x[10].cos()));
    // Formas diferentes são erro.
    let m = a.remodelar(&[10, 100]).unwrap();
    assert!(m.somar(dev, &a).is_err());
}

#[test]
fn reducoes_e_produto_escalar() {
    let Some(dev) = comum::device() else { return };
    let x: Vec<f64> = (0..10_000)
        .map(|i| ((i * 37) % 1000) as f64 - 500.0)
        .collect();
    let a = Array::vetor(dev, &x).unwrap();
    assert!(perto(a.soma(dev).unwrap(), x.iter().sum()));
    assert!(perto(
        a.media(dev).unwrap().unwrap(),
        x.iter().sum::<f64>() / 10_000.0
    ));
    assert_eq!(a.minimo(dev).unwrap(), Some(-500.0));
    assert_eq!(a.maximo(dev).unwrap(), Some(499.0));
    let dot = a.produto_escalar(dev, &a).unwrap();
    assert!(perto(dot, x.iter().map(|v| v * v).sum()));
    let f = Array::faixa::<f32>(dev, 5).unwrap();
    assert_eq!(
        f.para_vec::<f32>(dev).unwrap(),
        vec![0.0, 1.0, 2.0, 3.0, 4.0]
    );
    let vazio = Array::vetor::<f64>(dev, &[]).unwrap();
    assert_eq!(vazio.soma(dev).unwrap(), 0.0);
    assert_eq!(vazio.media(dev).unwrap(), None);
}

fn matmul_host(a: &[f64], b: &[f64], m: usize, k: usize, n: usize) -> Vec<f64> {
    let mut c = vec![0.0; m * n];
    for i in 0..m {
        for j in 0..n {
            for t in 0..k {
                c[i * n + j] += a[i * k + t] * b[t * n + j];
            }
        }
    }
    c
}

#[test]
fn matmul_e_transposta() {
    let Some(dev) = comum::device() else { return };
    for (m, k, n) in [
        (1, 1, 1),
        (3, 5, 2),
        (16, 16, 16),
        (33, 17, 65),
        (100, 70, 40),
    ] {
        let a: Vec<f64> = (0..m * k).map(|i| ((i * 7) % 13) as f64 - 6.0).collect();
        let b: Vec<f64> = (0..k * n).map(|i| ((i * 5) % 11) as f64 * 0.5).collect();
        let da = Array::de_slice(dev, &a, &[m, k]).unwrap();
        let db = Array::de_slice(dev, &b, &[k, n]).unwrap();
        let c: Vec<f64> = da.matmul(dev, &db).unwrap().para_vec(dev).unwrap();
        let esperado = matmul_host(&a, &b, m, k, n);
        for i in 0..m * n {
            assert!(
                perto(c[i], esperado[i]),
                "{m}x{k}x{n} [{i}]: {} vs {}",
                c[i],
                esperado[i]
            );
        }
        let t = da.transpor(dev).unwrap();
        assert_eq!(t.forma(), &[k, m]);
        let tv: Vec<f64> = t.para_vec(dev).unwrap();
        for r in 0..m {
            for s in 0..k {
                assert_eq!(tv[s * m + r], a[r * k + s]);
            }
        }
    }
    // Inteiros: matmul exato com promoção i32 × i32 = i32.
    let a = Array::de_slice(dev, &[1i32, 2, 3, 4], &[2, 2]).unwrap();
    let c: Vec<i32> = a.matmul(dev, &a).unwrap().para_vec(dev).unwrap();
    assert_eq!(c, vec![7, 10, 15, 22]);
    assert!(
        a.matmul(dev, &Array::de_slice(dev, &[1i32, 2, 3], &[3, 1]).unwrap())
            .is_err()
    );
}

#[test]
fn coluna_e_array_compartilham_o_modelo() {
    let Some(dev) = comum::device() else { return };
    let s = polars::prelude::Series::new("x".into(), &[1.0f64, 2.0, 3.0]);
    let c = titan_gpu::Column::de_series(dev, &s).unwrap();
    let a = Array::de_coluna(&c, dev).unwrap();
    let dobro = a.escalar(dev, Op::Mul, 2.0).unwrap();
    let volta = dobro
        .como_coluna(dev)
        .unwrap()
        .para_series(dev, "x".into())
        .unwrap();
    assert_eq!(
        volta.f64().unwrap().to_vec_null_aware().left().unwrap(),
        vec![2.0, 4.0, 6.0]
    );
}

#[test]
fn arquivo_direto_para_a_gpu_e_de_volta() {
    let Some(dev) = comum::device() else { return };
    let dir = std::env::temp_dir().join(format!("titan-gpu-io-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let caminho = dir.join("m.bin");
    let caminho = caminho.to_str().unwrap();
    let x: Vec<f32> = (0..3 * 1_000_000)
        .map(|i| (i % 1000) as f32 * 0.5)
        .collect();
    let a = Array::de_slice(dev, &x, &[3, 1_000_000]).unwrap();
    a.para_arquivo(dev, caminho).unwrap();
    assert_eq!(std::fs::metadata(caminho).unwrap().len(), 12_000_000);
    let b = Array::de_arquivo::<f32>(dev, caminho, &[3, 1_000_000]).unwrap();
    assert_eq!(b.para_vec::<f32>(dev).unwrap(), x);
    // Forma maior que o arquivo é erro em português.
    let erro = Array::de_arquivo::<f32>(dev, caminho, &[4, 1_000_000]).unwrap_err();
    assert!(erro.to_string().contains("pede"), "{erro}");
    let erro = Array::de_arquivo::<f32>(dev, "/nao/existe.bin", &[1]).unwrap_err();
    assert_eq!(erro.tipo, titan_gpu::TipoErro::Arquivo);
    std::fs::remove_dir_all(&dir).unwrap();
}
