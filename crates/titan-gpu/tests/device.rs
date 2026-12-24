//! Testes da camada de dispositivo. Rodam no dispositivo OpenCL padrão; sem
//! nenhum, só o teste de ausência roda de fato.

use titan_gpu::{Device, TipoErro};

fn device() -> Option<Device> {
    match Device::novo(None) {
        Ok(d) => Some(d),
        Err(e) if e.tipo == TipoErro::SemDispositivo => None,
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn lista_dispositivos_sem_panico() {
    let lista = titan_gpu::device::dispositivos().expect("lista dispositivos");
    for d in &lista {
        assert!(!d.nome.is_empty());
    }
}

#[test]
fn indice_inexistente_e_erro_sem_dispositivo() {
    let erro = Device::novo(Some(1_000_000)).err().expect("devia falhar");
    assert_eq!(erro.tipo, TipoErro::SemDispositivo);
    assert!(erro.to_string().starts_with("nenhum dispositivo OpenCL"));
}

#[test]
fn ida_e_volta_de_buffer() {
    let Some(dev) = device() else { return };
    let dados: Vec<i64> = (0..10_000).map(|i| i * 3 - 7).collect();
    let buf = dev.enviar(&dados).unwrap();
    assert_eq!(buf.bytes(), dados.len() * 8);
    assert_eq!(dev.ler::<i64>(&buf, 0, dados.len()).unwrap(), dados);
    assert_eq!(dev.ler::<i64>(&buf, 10, 2).unwrap(), vec![23, 26]);
    let erro = dev.ler::<i64>(&buf, 9_999, 2).unwrap_err();
    assert_eq!(erro.tipo, TipoErro::ArgumentoInvalido);
}

#[test]
fn kernel_proprio_e_reducao() {
    let Some(dev) = device() else { return };
    let fonte = "__kernel void dobro(__global const T* x, __global T* y, uint n) {\n\
                 uint i = get_global_id(0); if (i < n) y[i] = x[i] * 2; }\n";
    let dados: Vec<i32> = (0..1000).collect();
    let x = dev.enviar(&dados).unwrap();
    let y = dev.alocar_de::<i32>(dados.len()).unwrap();
    let mut k = dev.kernel(fonte, "dobro", &[("T", "int")]).unwrap();
    k.arg_buffer(0, &x)
        .unwrap()
        .arg_buffer(1, &y)
        .unwrap()
        .arg(2, 1000u32)
        .unwrap();
    let wg = dev.tamanho_grupo(&k, 256).unwrap();
    dev.lancar(&k, 1000usize.div_ceil(wg) * wg, wg).unwrap();
    let soma: i32 = dev.reduzir(&y, 1000, "(a + b)", "0", 0).unwrap();
    assert_eq!(soma, 999 * 1000);
    let erro = dev.kernel("__kernel void f( {", "f", &[]).err().unwrap();
    assert_eq!(erro.tipo, TipoErro::Compilacao);
}

#[test]
fn buffer_sobrevive_ao_device_e_troca_de_thread() {
    let Some(dev) = device() else { return };
    let buf = dev.enviar(&[1.5f32, 2.5]).unwrap();
    let lido = std::thread::scope(|s| {
        s.spawn(|| dev.ler::<f32>(&buf, 0, 2).unwrap())
            .join()
            .unwrap()
    });
    assert_eq!(lido, vec![1.5, 2.5]);
    drop(dev);
    drop(buf);
}

/// Regressão: criar contextos em várias threads ao mesmo tempo, sem nenhuma
/// chamada OpenCL antes, derrubava o processo (corrida na inicialização do
/// ICD loader/PoCL). A `OpenCL::Compute` serializa a enumeração e a criação.
#[test]
fn contextos_concorrentes_nao_derrubam_o_processo() {
    if device().is_none() {
        return;
    }
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                let d = Device::novo(None).unwrap();
                let b = d.enviar(&[1i32, 2, 3]).unwrap();
                assert_eq!(d.ler::<i32>(&b, 0, 3).unwrap(), vec![1, 2, 3]);
            });
        }
    });
}
