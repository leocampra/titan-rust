//! Join por igualdade de chaves e `distinct`, sobre o agrupamento por
//! ordenação de [`super::agrupa`] (o `cudf::inner_join`/`left_join` e o
//! `cudf::distinct`, por sort-merge em vez de hash).
//!
//! As chaves dos dois lados são concatenadas (esquerda primeiro) e agrupadas.
//! Como a ordenação é estável, dentro de cada grupo as linhas da esquerda vêm
//! antes das da direita, ambas na ordem original: o grupo `[a, b)` com `L`
//! linhas da esquerda gera os pares `L × R` sem nenhuma busca. Os pares saem
//! na ordem da esquerda (e, empatando, da direita), que satisfaz o
//! `maintain_order` `left`/`left_right` e o "sem ordem" do Polars.

use crate::column::{Column, DType};
use crate::device::{Buffer, Device, ErroGpu, Resultado};
use crate::ops::agrupa::{Grupos, agrupar};
use crate::ops::reorganiza::{concatenar, faixa};
use crate::ops::{COMUM, defines_base};

const PARES: &str = r#"
#define SEM_LINHA 0xFFFFFFFFu
/* Chave válida por linha: 1 se nenhuma coluna da chave é nula. */
__kernel void valido_e(uint n, __global const uchar* m, __global uchar* ok)
{
    const uint i = get_global_id(0);
    if (i >= n) return;
    if (!titan_valido(m, i)) ok[i] = 0;
}

__kernel void conta(uint g, __global const uint* ini, __global const uint* perm,
                    uint nl, __global const uchar* ok, uint nulos_iguais,
                    uint esquerda, __global uint* lados, __global uint* total)
{
    const uint gid = get_global_id(0);
    if (gid >= g) return;
    const uint a = ini[gid], b = ini[gid + 1];
    uint l = 0;
    while (a + l < b && perm[a + l] < nl) l++;
    const uint r = (b - a) - l;
    const uint casa = nulos_iguais || ok[perm[a]];
    lados[gid] = l;
    total[gid] = casa ? (esquerda ? l * max(r, 1u) : l * r) : (esquerda ? l : 0u);
}

__kernel void escreve(uint g, __global const uint* ini, __global const uint* perm,
                      uint nl, __global const uchar* ok, uint nulos_iguais,
                      __global const uint* lados, __global const uint* offs,
                      __global uint* li, __global uint* ri)
{
    const uint gid = get_global_id(0);
    if (gid >= g) return;
    const uint a = ini[gid], b = ini[gid + 1];
    const uint l = lados[gid];
    const uint r = (b - a) - l;
    const uint casa = nulos_iguais || ok[perm[a]];
    const uint rr = casa ? r : 0u;
    uint o = offs[gid];
    for (uint x = 0; x < l; ++x) {
        if (rr == 0) {
            if (ESQUERDA) { li[o] = perm[a + x]; ri[o] = SEM_LINHA; o++; }
            continue;
        }
        for (uint y = 0; y < rr; ++y) {
            li[o] = perm[a + x];
            ri[o] = perm[a + l + y] - nl;
            o++;
        }
    }
}
"#;

fn lancar(dev: &Device, k: &crate::Kernel, itens: usize) -> Resultado<()> {
    if itens == 0 {
        return Ok(());
    }
    let wg = dev.tamanho_grupo(k, 256)?;
    dev.lancar(k, itens.div_ceil(wg) * wg, wg)
}

/// Pares de linhas (esquerda, direita) de um join; na direita, `SEM_LINHA`
/// marca "sem par" (left join).
pub struct Pares {
    pub esquerda: Buffer,
    pub direita: Buffer,
    pub quantidade: usize,
}

/// Join por igualdade das chaves (`esq[i]` com `dir[i]`, mesmo dtype).
/// `esquerda = true` faz left join; senão inner.
pub fn juntar(
    dev: &Device,
    esq: &[Column],
    dir: &[Column],
    esquerda: bool,
    nulos_iguais: bool,
) -> Resultado<Pares> {
    if esq.len() != dir.len() || esq.is_empty() {
        return Err(ErroGpu::nao_suportado(
            "join sem chaves ou com chaves desbalanceadas",
        ));
    }
    let nl = esq[0].len();
    let nr = dir[0].len();
    let todas: Vec<Column> = esq
        .iter()
        .zip(dir)
        .map(|(a, b)| concatenar(dev, a, b))
        .collect::<Resultado<_>>()?;
    let n = nl + nr;
    let refs: Vec<&Column> = todas.iter().collect();
    let grupos = agrupar(dev, &refs)?;
    let g = grupos.quantidade;
    let fonte = format!("{COMUM}{PARES}");
    let mut defines = defines_base(dev);
    defines.push(("ESQUERDA", if esquerda { "1" } else { "0" }));

    // Validade da chave composta por linha.
    let ok = dev.alocar(n.max(1))?;
    dev.preencher(&ok, n, 1u8)?;
    for c in &todas {
        if let Some(m) = c.validade() {
            let mut k = dev.kernel(&fonte, "valido_e", &defines)?;
            k.arg(0, n as u32)?.arg_buffer(1, m)?.arg_buffer(2, &ok)?;
            lancar(dev, &k, n)?;
        }
    }

    let lados = dev.alocar_de::<u32>(g.max(1))?;
    let total = dev.alocar_de::<u32>(g.max(1))?;
    if g == 0 {
        return Ok(Pares {
            esquerda: dev.alocar(0)?,
            direita: dev.alocar(0)?,
            quantidade: 0,
        });
    }
    let mut kc = dev.kernel(&fonte, "conta", &defines)?;
    kc.arg(0, g as u32)?
        .arg_buffer(1, &grupos.inicios)?
        .arg_buffer(2, &grupos.perm)?
        .arg(3, nl as u32)?
        .arg_buffer(4, &ok)?
        .arg(5, u32::from(nulos_iguais))?
        .arg(6, u32::from(esquerda))?
        .arg_buffer(7, &lados)?
        .arg_buffer(8, &total)?;
    lancar(dev, &kc, g)?;
    // Total em 64 bits no host: o produto L × R pode passar de 2^32.
    let totais: Vec<u32> = dev.ler(&total, 0, g)?;
    let m: u64 = totais.iter().map(|&t| t as u64).sum();
    if m > (u32::MAX >> 1) as u64 {
        return Err(ErroGpu::nao_suportado(
            "join com mais de 2^31-1 linhas de saída",
        ));
    }
    let m = m as usize;
    let offs = dev.alocar_de::<u32>(g)?;
    dev.scan::<u32>(&total, &offs, g, "(a + b)", "0u", true)?;
    let li = dev.alocar_de::<u32>(m)?;
    let ri = dev.alocar_de::<u32>(m)?;
    if m > 0 {
        let mut ke = dev.kernel(&fonte, "escreve", &defines)?;
        ke.arg(0, g as u32)?
            .arg_buffer(1, &grupos.inicios)?
            .arg_buffer(2, &grupos.perm)?
            .arg(3, nl as u32)?
            .arg_buffer(4, &ok)?
            .arg(5, u32::from(nulos_iguais))?
            .arg_buffer(6, &lados)?
            .arg_buffer(7, &offs)?
            .arg_buffer(8, &li)?
            .arg_buffer(9, &ri)?;
        lancar(dev, &ke, g)?;
    }
    // Ordem da esquerda, desempatada pela direita: duas passadas estáveis.
    let ordem = faixa(dev, 0, m)?;
    if m > 1 {
        let chave = dev.alocar_de::<u32>(m)?;
        dev.copiar(&ri, 0, &chave, 0, m * 4)?;
        dev.ordenar::<u32>(&chave, Some(&ordem), m, false)?;
        let li_col = Column::nova(DType::U32, m, clonar(dev, &li, m * 4)?, None, 0);
        let li_ord = crate::ops::reorganiza::gather(dev, &li_col, &ordem, m)?;
        dev.copiar(li_ord.dados(), 0, &chave, 0, m * 4)?;
        dev.ordenar::<u32>(&chave, Some(&ordem), m, false)?;
    }
    let li_col = Column::nova(DType::U32, m, li, None, 0);
    let ri_col = Column::nova(DType::U32, m, ri, None, 0);
    let esq_final = crate::ops::reorganiza::gather(dev, &li_col, &ordem, m)?;
    let dir_final = crate::ops::reorganiza::gather(dev, &ri_col, &ordem, m)?;
    Ok(Pares {
        esquerda: clonar(dev, esq_final.dados(), m * 4)?,
        direita: clonar(dev, dir_final.dados(), m * 4)?,
        quantidade: m,
    })
}

fn clonar(dev: &Device, buf: &Buffer, bytes: usize) -> Resultado<Buffer> {
    let novo = dev.alocar(bytes)?;
    if bytes > 0 {
        dev.copiar(buf, 0, &novo, 0, bytes)?;
    }
    Ok(novo)
}

/// Qual linha de cada grupo de duplicatas o `distinct` mantém.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manter {
    Primeira,
    Ultima,
    /// Só grupos sem duplicata.
    Nenhuma,
}

const ESCOLHE: &str = r#"
__kernel void escolhe(uint g, __global const uint* ini, __global const uint* perm,
                      uint modo, __global uint* idx, __global uint* flag)
{
    const uint gid = get_global_id(0);
    if (gid >= g) return;
    const uint a = ini[gid], b = ini[gid + 1];
    idx[gid] = modo == 1u ? perm[b - 1] : perm[a];
    flag[gid] = (modo != 2u) || (b - a == 1u);
}
"#;

/// Índices (na entrada) das linhas que o `distinct` mantém, em ordem
/// crescente de posição, e quantos são.
pub fn distintas(dev: &Device, chaves: &[&Column], manter: Manter) -> Resultado<(Buffer, usize)> {
    let grupos: Grupos = agrupar(dev, chaves)?;
    let g = grupos.quantidade;
    if g == 0 {
        return Ok((dev.alocar(0)?, 0));
    }
    let idx = dev.alocar_de::<u32>(g)?;
    let flag = dev.alocar(g)?;
    let flag_u32 = dev.alocar_de::<u32>(g)?;
    let modo: u32 = match manter {
        Manter::Primeira => 0,
        Manter::Ultima => 1,
        Manter::Nenhuma => 2,
    };
    let defines = defines_base(dev);
    let mut k = dev.kernel(&format!("{COMUM}{ESCOLHE}"), "escolhe", &defines)?;
    k.arg(0, g as u32)?
        .arg_buffer(1, &grupos.inicios)?
        .arg_buffer(2, &grupos.perm)?
        .arg(3, modo)?
        .arg_buffer(4, &idx)?
        .arg_buffer(5, &flag_u32)?;
    lancar(dev, &k, g)?;
    // Compacta pelos flags (u32 → bool de 1 byte) e ordena por posição.
    let flags: Vec<u32> = dev.ler(&flag_u32, 0, g)?;
    let bytes: Vec<u8> = flags.iter().map(|&f| f as u8).collect();
    dev.escrever(&flag, 0, &bytes)?;
    let predicado = Column::nova(DType::Bool, g, flag, None, 0);
    let (sel, m) = crate::ops::reorganiza::indices_verdadeiros(dev, &predicado)?;
    let idx_col = Column::nova(DType::U32, g, idx, None, 0);
    let escolhidas = crate::ops::reorganiza::gather(dev, &idx_col, &sel, m)?;
    let saida = clonar(dev, escolhidas.dados(), m * 4)?;
    if m > 1 {
        dev.ordenar::<u32>(&saida, None, m, false)?;
    }
    Ok((saida, m))
}
