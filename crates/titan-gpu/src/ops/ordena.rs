//! Ordenação por várias chaves com nulos (o `cudf::sorted_order`).
//!
//! A `OpenCL::Compute` só ordena chaves de 32 bits, mas o radix sort dela é
//! **estável**. A permutação sai de várias passadas, da menos para a mais
//! significativa: para cada chave (da última para a primeira), as metades de
//! 32 bits do valor transformado (a baixa antes da alta) e, por fim, a flag de
//! nulo. Cada passada lê a chave já na ordem da permutação corrente e ordena a
//! permutação junto.
//!
//! O valor vira um inteiro sem sinal que preserva a ordem: inteiros com sinal
//! invertem o bit de sinal; floats usam o truque IEEE (negativos invertidos por
//! inteiro, positivos com o bit de sinal ligado), com NaN canônico (maior que
//! tudo, como no Polars) e `-0.0` igual a `0.0`. Decrescente inverte os bits.
//! Linhas nulas recebem chave 0 nas passadas de valor, para manterem entre si
//! a ordem original.

use crate::column::{Column, DType};
use crate::device::{Buffer, Device, ErroGpu, Resultado};
use crate::ops::reorganiza::faixa;
use crate::ops::{COMUM, defines_base, exigir_fixo, exigir_fp64};

/// Uma chave de ordenação.
pub struct Chave<'a> {
    pub coluna: &'a Column,
    pub decrescente: bool,
    pub nulos_no_fim: bool,
}

const CHAVE: &str = r#"
inline ulong titan_ordem(T v)
{
#if TIPO_ORDEM == 0
    return (ulong)v;
#elif TIPO_ORDEM == 1
    return ((ulong)(long)v) ^ 0x8000000000000000UL;
#elif TIPO_ORDEM == 2
    float f = (float)v;
    uint b = isnan(f) ? 0x7fc00000u : (f == 0.0f ? 0u : as_uint(f));
    b = (b & 0x80000000u) ? ~b : (b | 0x80000000u);
    return ((ulong)b) << 32;
#else
    double f = (double)v;
    ulong b = isnan(f) ? 0x7ff8000000000000UL : (f == 0.0 ? 0UL : as_ulong(f));
    return (b & 0x8000000000000000UL) ? ~b : (b | 0x8000000000000000UL);
#endif
}

__kernel void chave(uint n, __global const T* x, __global const uchar* mx,
                    uint tm, __global const uint* perm, __global uint* k,
                    uint parte, uint decrescente)
{
    const uint i = get_global_id(0);
    if (i >= n) return;
    const uint j = perm[i];
    const uint ok = tm ? titan_valido(mx, j) : 1u;
    ulong u = titan_ordem(x[j]);
    if (decrescente) u = ~u;
    k[i] = ok ? (uint)(parte ? (u >> 32) : u) : 0u;
}

__kernel void chave_nulo(uint n, __global const uchar* mx,
                         __global const uint* perm, __global uint* k,
                         uint nulos_no_fim)
{
    const uint i = get_global_id(0);
    if (i >= n) return;
    const uint nulo = !titan_valido(mx, perm[i]);
    k[i] = nulos_no_fim ? nulo : !nulo;
}
"#;

/// Código de ordem do dtype e quais metades de 32 bits do `ulong`
/// transformado carregam informação (baixa = 0, alta = 1), na ordem das
/// passadas.
fn ordem(d: DType) -> (u32, &'static [u32]) {
    match d {
        // Até 32 bits, o valor ordenável inteiro cabe na metade baixa…
        DType::Bool | DType::U8 | DType::U16 | DType::U32 | DType::Str => (0, &[0]),
        // …mas com sinal a inversão do bit 63 só aparece na alta: usa as duas.
        DType::I8 | DType::I16 | DType::I32 | DType::I64 => (1, &[0, 1]),
        DType::U64 => (0, &[0, 1]),
        // O float é colocado na metade alta.
        DType::F32 => (2, &[1]),
        DType::F64 => (3, &[0, 1]),
    }
}

fn lancar(dev: &Device, k: &crate::Kernel, n: usize) -> Resultado<()> {
    let wg = dev.tamanho_grupo(k, 256)?;
    dev.lancar(k, n.div_ceil(wg) * wg, wg)
}

/// Permutação (u32) que ordena as linhas pelas `chaves`, estável.
pub fn permutacao(dev: &Device, n: usize, chaves: &[Chave<'_>]) -> Resultado<Buffer> {
    let dtypes: Vec<DType> = chaves.iter().map(|c| c.coluna.dtype()).collect();
    exigir_fixo(&dtypes, "ordenação")?;
    exigir_fp64(dev, &dtypes)?;
    if n > (u32::MAX >> 1) as usize {
        return Err(ErroGpu::nao_suportado("tabela com mais de 2^31-1 linhas"));
    }
    let perm = faixa(dev, 0, n)?;
    if n <= 1 {
        return Ok(perm);
    }
    let k = dev.alocar_de::<u32>(n)?;
    let vazio = dev.alocar(0)?;
    let fonte = format!("{COMUM}{CHAVE}");
    for chave in chaves.iter().rev() {
        let d = chave.coluna.dtype();
        let (tipo_ordem, partes) = ordem(d);
        let codigo = tipo_ordem.to_string();
        let mut defines = defines_base(dev);
        defines.extend([("T", d.nome_cl()), ("TIPO_ORDEM", codigo.as_str())]);
        for &parte in partes {
            let mut kc = dev.kernel(&fonte, "chave", &defines)?;
            kc.arg(0, n as u32)?
                .arg_buffer(1, chave.coluna.dados())?
                .arg_buffer(2, chave.coluna.validade().unwrap_or(&vazio))?
                .arg(3, u32::from(chave.coluna.validade().is_some()))?
                .arg_buffer(4, &perm)?
                .arg_buffer(5, &k)?
                .arg(6, parte)?
                .arg(7, u32::from(chave.decrescente))?;
            lancar(dev, &kc, n)?;
            dev.ordenar::<u32>(&k, Some(&perm), n, false)?;
        }
        if let Some(mascara) = chave.coluna.validade() {
            let mut kn = dev.kernel(&fonte, "chave_nulo", &defines)?;
            kn.arg(0, n as u32)?
                .arg_buffer(1, mascara)?
                .arg_buffer(2, &perm)?
                .arg_buffer(3, &k)?
                .arg(4, u32::from(chave.nulos_no_fim))?;
            lancar(dev, &kn, n)?;
            dev.ordenar::<u32>(&k, Some(&perm), n, false)?;
        }
    }
    Ok(perm)
}
