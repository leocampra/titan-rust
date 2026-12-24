//! Reorganização de linhas: `gather` por índices (a base de filtro, slice e
//! sort), compactação por máscara booleana e sequências de índices. O
//! `cudf::gather` e o `cudf::apply_boolean_mask` em OpenCL.

use crate::column::{Column, bytes_mascara};
use crate::device::{Buffer, Device, ErroGpu, Resultado};
use crate::ops::{COMUM, defines_base, exigir_fp64};

/// Índice que, num `gather`, produz uma linha nula (lado sem par de um join).
pub const SEM_LINHA: u32 = u32::MAX;

const GATHER: &str = r#"
#define SEM_LINHA 0xFFFFFFFFu
__kernel void gather(uint m, __global const T* x, __global const uchar* mx,
                     uint tm, __global const uint* idx, __global T* y,
                     __global uchar* my, __global uint* nn)
{
    const uint base = get_global_id(0) * 8u;
    if (base >= m) return;
    const uint fim = min(m - base, 8u);
    uchar mascara = 0;
    for (uint r = 0; r < fim; ++r) {
        const uint j = idx[base + r];
        if (j == SEM_LINHA) {
            y[base + r] = (T)0;
            continue;
        }
        y[base + r] = x[j];
        const uint ok = tm ? titan_valido(mx, j) : 1u;
        mascara |= (uchar)(ok << r);
    }
    my[base >> 3] = mascara;
    if (fim - popcount(mascara) != 0) atomic_add(nn, fim - popcount(mascara));
}
"#;

const MARCA: &str = r#"
__kernel void marca(uint n, __global const uchar* p, __global const uchar* mp,
                    uint tm, __global uint* flags)
{
    const uint i = get_global_id(0);
    if (i >= n) return;
    flags[i] = (p[i] != 0 && (!tm || titan_valido(mp, i))) ? 1u : 0u;
}

__kernel void espalha(uint n, __global const uint* flags,
                      __global const uint* pos, __global uint* idx)
{
    const uint i = get_global_id(0);
    if (i >= n) return;
    if (flags[i]) idx[pos[i]] = i;
}
"#;

fn lancar_1d(dev: &Device, k: &crate::Kernel, itens: usize) -> Resultado<()> {
    if itens == 0 {
        return Ok(());
    }
    let wg = dev.tamanho_grupo(k, 256)?;
    dev.lancar(k, itens.div_ceil(wg) * wg, wg)
}

const GATHER_TEXTO: &str = r#"
#define SEM_LINHA 0xFFFFFFFFu
__kernel void tamanhos(uint m, __global const uint* off, __global const uchar* mx,
                       uint tm, __global const uint* idx, __global uint* len)
{
    const uint i = get_global_id(0);
    if (i >= m) return;
    const uint j = idx[i];
    len[i] = (j == SEM_LINHA || (tm && !titan_valido(mx, j))) ? 0u : off[j + 1] - off[j];
}

__kernel void copia(uint m, __global const uchar* x, __global const uint* off,
                    __global const uint* idx, __global const uint* noff,
                    __global uchar* y)
{
    const uint i = get_global_id(0);
    if (i >= m) return;
    const uint j = idx[i];
    if (j == SEM_LINHA) return;
    const uint a = off[j], l = noff[i + 1] - noff[i];
    for (uint k = 0; k < l; ++k) y[noff[i] + k] = x[a + k];
}

__kernel void mascara(uint m, __global const uchar* mx, uint tm,
                      __global const uint* idx, __global uchar* my,
                      __global uint* nn)
{
    const uint base = get_global_id(0) * 8u;
    if (base >= m) return;
    const uint fim = min(m - base, 8u);
    uchar mascara = 0;
    for (uint r = 0; r < fim; ++r) {
        const uint j = idx[base + r];
        const uint ok = j != SEM_LINHA && (!tm || titan_valido(mx, j));
        mascara |= (uchar)(ok << r);
    }
    my[base >> 3] = mascara;
    if (fim - popcount(mascara) != 0) atomic_add(nn, fim - popcount(mascara));
}
"#;

/// `gather` de uma coluna de texto: tamanhos, scan para os novos offsets e
/// cópia dos bytes.
fn gather_texto(dev: &Device, coluna: &Column, indices: &Buffer, m: usize) -> Resultado<Column> {
    let vazio = dev.alocar(0)?;
    let offs = coluna
        .offsets()
        .ok_or_else(|| ErroGpu::novo(crate::TipoErro::Interno, "coluna de texto sem offsets"))?;
    let noff = dev.alocar_de::<u32>(m + 1)?;
    if m == 0 {
        dev.escrever(&noff, 0, &[0u32])?;
        return Ok(Column::nova_texto(0, dev.alocar(0)?, noff, None, 0));
    }
    let fonte = format!("{COMUM}{GATHER_TEXTO}");
    let defines = defines_base(dev);
    let tm = u32::from(coluna.validade().is_some());
    let mascara_in = coluna.validade().unwrap_or(&vazio);
    let len = dev.alocar_de::<u32>(m)?;
    let mut k = dev.kernel(&fonte, "tamanhos", &defines)?;
    k.arg(0, m as u32)?
        .arg_buffer(1, offs)?
        .arg_buffer(2, mascara_in)?
        .arg(3, tm)?
        .arg_buffer(4, indices)?
        .arg_buffer(5, &len)?;
    lancar_1d(dev, &k, m)?;
    dev.scan::<u32>(&len, &noff, m, "(a + b)", "0u", true)?;
    let total =
        dev.ler::<u32>(&noff, m - 1, 1)?[0] as u64 + dev.ler::<u32>(&len, m - 1, 1)?[0] as u64;
    if total > u32::MAX as u64 {
        return Err(ErroGpu::nao_suportado("coluna de texto com mais de 4 GiB"));
    }
    dev.escrever(&noff, m, &[total as u32])?;
    let bytes = dev.alocar(total as usize)?;
    if total > 0 {
        let mut c = dev.kernel(&fonte, "copia", &defines)?;
        c.arg(0, m as u32)?
            .arg_buffer(1, coluna.dados())?
            .arg_buffer(2, offs)?
            .arg_buffer(3, indices)?
            .arg_buffer(4, &noff)?
            .arg_buffer(5, &bytes)?;
        lancar_1d(dev, &c, m)?;
    }
    let mascara = dev.alocar(bytes_mascara(m))?;
    let nulos = dev.enviar(&[0u32])?;
    let mut km = dev.kernel(&fonte, "mascara", &defines)?;
    km.arg(0, m as u32)?
        .arg_buffer(1, mascara_in)?
        .arg(2, tm)?
        .arg_buffer(3, indices)?
        .arg_buffer(4, &mascara)?
        .arg_buffer(5, &nulos)?;
    lancar_1d(dev, &km, m.div_ceil(8))?;
    let nulos = dev.ler::<u32>(&nulos, 0, 1)?[0] as usize;
    Ok(Column::nova_texto(m, bytes, noff, Some(mascara), nulos))
}

/// `coluna[indices[0..m]]`. Os índices precisam estar em `0..coluna.len()`,
/// ou ser [`SEM_LINHA`], que produz nulo.
pub fn gather(dev: &Device, coluna: &Column, indices: &Buffer, m: usize) -> Resultado<Column> {
    if coluna.dtype() == crate::DType::Str {
        return gather_texto(dev, coluna, indices, m);
    }
    exigir_fp64(dev, &[coluna.dtype()])?;
    let d = coluna.dtype();
    let dados = dev.alocar(m * d.tamanho())?;
    if m == 0 {
        return Ok(Column::nova(d, 0, dados, None, 0));
    }
    let mascara = dev.alocar(bytes_mascara(m))?;
    let nulos = dev.enviar(&[0u32])?;
    let vazio = dev.alocar(0)?;
    let mut defines = defines_base(dev);
    defines.push(("T", d.nome_cl()));
    let mut k = dev.kernel(&format!("{COMUM}{GATHER}"), "gather", &defines)?;
    k.arg(0, m as u32)?
        .arg_buffer(1, coluna.dados())?
        .arg_buffer(2, coluna.validade().unwrap_or(&vazio))?
        .arg(3, u32::from(coluna.validade().is_some()))?
        .arg_buffer(4, indices)?
        .arg_buffer(5, &dados)?
        .arg_buffer(6, &mascara)?
        .arg_buffer(7, &nulos)?;
    lancar_1d(dev, &k, m.div_ceil(8))?;
    let nulos = dev.ler::<u32>(&nulos, 0, 1)?[0] as usize;
    Ok(Column::nova(d, m, dados, Some(mascara), nulos))
}

/// Índices (u32) das linhas em que `predicado` (booleano) é verdadeiro e
/// válido, e quantos são. Nulo conta como falso, como no `filter` do Polars.
pub fn indices_verdadeiros(dev: &Device, predicado: &Column) -> Resultado<(Buffer, usize)> {
    if predicado.dtype() != crate::DType::Bool {
        return Err(ErroGpu::nao_suportado("predicado de filtro não booleano"));
    }
    let n = predicado.len();
    if n == 0 {
        return Ok((dev.alocar(0)?, 0));
    }
    let flags = dev.alocar_de::<u32>(n)?;
    let pos = dev.alocar_de::<u32>(n)?;
    let vazio = dev.alocar(0)?;
    let fonte = format!("{COMUM}{MARCA}");
    let defines = defines_base(dev);
    let mut k = dev.kernel(&fonte, "marca", &defines)?;
    k.arg(0, n as u32)?
        .arg_buffer(1, predicado.dados())?
        .arg_buffer(2, predicado.validade().unwrap_or(&vazio))?
        .arg(3, u32::from(predicado.validade().is_some()))?
        .arg_buffer(4, &flags)?;
    lancar_1d(dev, &k, n)?;
    dev.scan::<u32>(&flags, &pos, n, "(a + b)", "0u", true)?;
    let ultimo_pos = dev.ler::<u32>(&pos, n - 1, 1)?[0] as usize;
    let ultimo_flag = dev.ler::<u32>(&flags, n - 1, 1)?[0] as usize;
    let m = ultimo_pos + ultimo_flag;
    let idx = dev.alocar_de::<u32>(m)?;
    if m > 0 {
        let mut e = dev.kernel(&fonte, "espalha", &defines)?;
        e.arg(0, n as u32)?
            .arg_buffer(1, &flags)?
            .arg_buffer(2, &pos)?
            .arg_buffer(3, &idx)?;
        lancar_1d(dev, &e, n)?;
    }
    Ok((idx, m))
}

/// Índices `inicio..inicio + m` (u32).
pub fn faixa(dev: &Device, inicio: usize, m: usize) -> Resultado<Buffer> {
    let idx = dev.alocar_de::<u32>(m)?;
    if m > 0 {
        dev.sequencia::<u32>(&idx, m, inicio as u32, 1)?;
    }
    Ok(idx)
}

const CONCATENA: &str = r#"
__kernel void concatena(uint n1, uint n, __global const T* a,
                        __global const uchar* ma, uint ta,
                        __global const T* b, __global const uchar* mb, uint tb,
                        __global T* y, __global uchar* my, __global uint* nn)
{
    const uint base = get_global_id(0) * 8u;
    if (base >= n) return;
    const uint fim = min(n - base, 8u);
    uchar mascara = 0;
    for (uint r = 0; r < fim; ++r) {
        const uint i = base + r;
        uint ok;
        if (i < n1) {
            y[i] = a[i];
            ok = ta ? titan_valido(ma, i) : 1u;
        } else {
            y[i] = b[i - n1];
            ok = tb ? titan_valido(mb, i - n1) : 1u;
        }
        mascara |= (uchar)(ok << r);
    }
    my[base >> 3] = mascara;
    if (fim - popcount(mascara) != 0) atomic_add(nn, fim - popcount(mascara));
}
"#;

/// `a` seguida de `b` (mesmo dtype).
pub fn concatenar(dev: &Device, a: &Column, b: &Column) -> Resultado<Column> {
    crate::ops::exigir_fixo(&[a.dtype()], "concatenação")?;
    if a.dtype() != b.dtype() {
        return Err(ErroGpu::nao_suportado(format!(
            "concatenação de {:?} com {:?}",
            a.dtype(),
            b.dtype()
        )));
    }
    let d = a.dtype();
    exigir_fp64(dev, &[d])?;
    let n = a.len() + b.len();
    let dados = dev.alocar(n * d.tamanho())?;
    if n == 0 {
        return Ok(Column::nova(d, 0, dados, None, 0));
    }
    let mascara = dev.alocar(bytes_mascara(n))?;
    let nulos = dev.enviar(&[0u32])?;
    let vazio = dev.alocar(0)?;
    let mut defines = defines_base(dev);
    defines.push(("T", d.nome_cl()));
    let mut k = dev.kernel(&format!("{COMUM}{CONCATENA}"), "concatena", &defines)?;
    k.arg(0, a.len() as u32)?
        .arg(1, n as u32)?
        .arg_buffer(2, a.dados())?
        .arg_buffer(3, a.validade().unwrap_or(&vazio))?
        .arg(4, u32::from(a.validade().is_some()))?
        .arg_buffer(5, b.dados())?
        .arg_buffer(6, b.validade().unwrap_or(&vazio))?
        .arg(7, u32::from(b.validade().is_some()))?
        .arg_buffer(8, &dados)?
        .arg_buffer(9, &mascara)?
        .arg_buffer(10, &nulos)?;
    lancar_1d(dev, &k, n.div_ceil(8))?;
    let nulos = dev.ler::<u32>(&nulos, 0, 1)?[0] as usize;
    Ok(Column::nova(d, n, dados, Some(mascara), nulos))
}
