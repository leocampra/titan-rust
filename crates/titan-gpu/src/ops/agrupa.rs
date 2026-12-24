//! Agrupamento por ordenação (o `cudf::groupby` com `sort`): as linhas são
//! ordenadas pelas chaves (radix estável), as fronteiras entre chaves
//! diferentes viram o início de cada grupo e as agregações são reduções por
//! segmento.
//!
//! Igualdade de chave segue o `group_by` do Polars: nulo forma um grupo,
//! NaN é igual a NaN e `-0.0` é igual a `0.0`. Como a ordenação é estável, a
//! primeira linha de cada segmento é a primeira ocorrência do grupo na
//! entrada, o que dá `first`/`last` e `maintain_order`.

use crate::column::{Column, DType};
use crate::device::{Buffer, Device, ErroGpu, Resultado};
use crate::ops::ordena::{Chave, permutacao};
use crate::ops::reorganiza::gather;
use crate::ops::{COMUM, defines_base, exigir_fixo, exigir_fp64, limites_cl};

/// Grupos de uma tabela.
pub struct Grupos {
    /// Permutação que ordena as linhas pelas chaves.
    pub perm: Buffer,
    pub linhas: usize,
    pub quantidade: usize,
    /// Início de cada grupo na ordem de `perm` (u32), mais o fim (`linhas`).
    pub inicios: Buffer,
}

const FRONTEIRA: &str = r#"
__kernel void difere(uint n, __global const T* x, __global const uchar* mx,
                     uint tm, __global uint* flags)
{
    const uint i = get_global_id(0);
    if (i >= n) return;
    if (i == 0) { flags[0] = 1u; return; }
    const uint a = tm ? titan_valido(mx, i - 1) : 1u;
    const uint b = tm ? titan_valido(mx, i) : 1u;
    uint d = a != b;
    if (a && b) {
#if IS_FLOAT
        const T u = x[i - 1], v = x[i];
        d |= !((u == v) || (isnan(u) && isnan(v)));
#else
        d |= x[i - 1] != x[i];
#endif
    }
    if (d) flags[i] = 1u;
}

__kernel void inicios(uint n, __global const uint* flags,
                      __global const uint* pos, __global uint* ini)
{
    const uint i = get_global_id(0);
    if (i >= n) return;
    if (flags[i]) ini[pos[i]] = i;
}
"#;

fn lancar(dev: &Device, k: &crate::Kernel, itens: usize) -> Resultado<()> {
    if itens == 0 {
        return Ok(());
    }
    let wg = dev.tamanho_grupo(k, 256)?;
    dev.lancar(k, itens.div_ceil(wg) * wg, wg)
}

/// Agrupa as linhas pelas `chaves` (todas com o mesmo número de linhas).
pub fn agrupar(dev: &Device, chaves: &[&Column]) -> Resultado<Grupos> {
    let n = chaves.first().map_or(0, |c| c.len());
    let dtypes: Vec<DType> = chaves.iter().map(|c| c.dtype()).collect();
    exigir_fixo(&dtypes, "agrupamento")?;
    exigir_fp64(dev, &dtypes)?;
    let ordem: Vec<Chave<'_>> = chaves
        .iter()
        .map(|c| Chave {
            coluna: c,
            decrescente: false,
            nulos_no_fim: false,
        })
        .collect();
    let perm = permutacao(dev, n, &ordem)?;
    if n == 0 {
        let inicios = dev.enviar(&[0u32])?;
        return Ok(Grupos {
            perm,
            linhas: 0,
            quantidade: 0,
            inicios,
        });
    }
    let flags = dev.alocar_de::<u32>(n)?;
    dev.preencher(&flags, n, 0u32)?;
    let vazio = dev.alocar(0)?;
    let fonte = format!("{COMUM}{FRONTEIRA}");
    for chave in chaves {
        let ordenada = gather(dev, chave, &perm, n)?;
        let mut defines = defines_base(dev);
        defines.extend([
            ("T", ordenada.dtype().nome_cl()),
            (
                "IS_FLOAT",
                if ordenada.dtype().is_float() {
                    "1"
                } else {
                    "0"
                },
            ),
        ]);
        let mut k = dev.kernel(&fonte, "difere", &defines)?;
        k.arg(0, n as u32)?
            .arg_buffer(1, ordenada.dados())?
            .arg_buffer(2, ordenada.validade().unwrap_or(&vazio))?
            .arg(3, u32::from(ordenada.validade().is_some()))?
            .arg_buffer(4, &flags)?;
        lancar(dev, &k, n)?;
    }
    let pos = dev.alocar_de::<u32>(n)?;
    dev.scan::<u32>(&flags, &pos, n, "(a + b)", "0u", true)?;
    let g =
        dev.ler::<u32>(&pos, n - 1, 1)?[0] as usize + dev.ler::<u32>(&flags, n - 1, 1)?[0] as usize;
    let inicios = dev.alocar_de::<u32>(g + 1)?;
    // A fonte também tem `difere`, que precisa de `T`: defines neutros.
    let mut defines = defines_base(dev);
    defines.extend([("T", "uint"), ("IS_FLOAT", "0")]);
    let mut k = dev.kernel(&fonte, "inicios", &defines)?;
    k.arg(0, n as u32)?
        .arg_buffer(1, &flags)?
        .arg_buffer(2, &pos)?
        .arg_buffer(3, &inicios)?;
    lancar(dev, &k, n)?;
    dev.escrever(&inicios, g, &[n as u32])?;
    Ok(Grupos {
        perm,
        linhas: n,
        quantidade: g,
        inicios,
    })
}

const POR_GRUPO: &str = r#"
__kernel void por_grupo(uint g, __global const uint* ini, __global const T* x,
                        __global const uchar* mx, uint tm,
                        __global ACC* soma, __global T* mn, __global T* mx_,
                        __global uint* validos, __global uint* nans,
                        __global T* primeiro, __global uint* primeiro_ok,
                        __global T* ultimo, __global uint* ultimo_ok)
{
    const uint gid = get_global_id(0);
    if (gid >= g) return;
    const uint a = ini[gid], b = ini[gid + 1];
    ACC s = (ACC)0;
    T lo = T_MAIOR, hi = T_MENOR;
    uint v = 0, nn = 0;
    for (uint i = a; i < b; ++i) {
        if (tm && !titan_valido(mx, i)) continue;
        const T x_i = x[i];
        v++;
        s += CONVERTE(x_i);
#if IS_FLOAT
        if (isnan(x_i)) { nn++; continue; }
#endif
        lo = x_i < lo ? x_i : lo;
        hi = x_i > hi ? x_i : hi;
    }
    soma[gid] = s; mn[gid] = lo; mx_[gid] = hi; validos[gid] = v; nans[gid] = nn;
    primeiro[gid] = x[a]; primeiro_ok[gid] = tm ? titan_valido(mx, a) : 1u;
    ultimo[gid] = x[b - 1]; ultimo_ok[gid] = tm ? titan_valido(mx, b - 1) : 1u;
}
"#;

/// Estatísticas de uma coluna de valores por grupo, no host.
pub struct PorGrupo {
    pub soma_f: Vec<f64>,
    pub soma_u: Vec<u64>,
    pub min: Vec<f64>,
    pub max: Vec<f64>,
    pub min_i: Vec<i128>,
    pub max_i: Vec<i128>,
    pub validos: Vec<u32>,
    pub nans: Vec<u32>,
    pub primeiro: Vec<f64>,
    pub primeiro_i: Vec<i128>,
    pub primeiro_ok: Vec<u32>,
    pub ultimo: Vec<f64>,
    pub ultimo_i: Vec<i128>,
    pub ultimo_ok: Vec<u32>,
    pub tamanhos: Vec<u32>,
}

/// Reduz `valores` (na ordem **original**) por grupo.
pub fn por_grupo(dev: &Device, grupos: &Grupos, valores: &Column) -> Resultado<PorGrupo> {
    let d = valores.dtype();
    exigir_fixo(&[d], "agregação por grupo")?;
    exigir_fp64(dev, &[d])?;
    let g = grupos.quantidade;
    let ordenada = gather(dev, valores, &grupos.perm, grupos.linhas)?;
    let (acc, converte) = match d {
        DType::F64 => ("double", "(double)(v)"),
        DType::F32 if dev.info().fp64 => ("double", "(double)(v)"),
        DType::F32 => ("float", "(v)"),
        DType::I8 | DType::I16 | DType::I32 | DType::I64 => ("ulong", "(ulong)(long)(v)"),
        _ => ("ulong", "(ulong)(v)"),
    };
    let (menor, maior) = limites_cl(d);
    let mut defines = defines_base(dev);
    defines.extend([
        ("T", d.nome_cl()),
        ("ACC", acc),
        ("CONVERTE(v)", converte),
        ("T_MENOR", menor),
        ("T_MAIOR", maior),
        ("IS_FLOAT", if d.is_float() { "1" } else { "0" }),
    ]);
    let acc_bytes = if acc == "float" { 4 } else { 8 };
    let tam = d.tamanho();
    let soma = dev.alocar(g.max(1) * acc_bytes)?;
    let mn = dev.alocar(g.max(1) * tam)?;
    let mx = dev.alocar(g.max(1) * tam)?;
    let validos = dev.alocar_de::<u32>(g.max(1))?;
    let nans = dev.alocar_de::<u32>(g.max(1))?;
    let primeiro = dev.alocar(g.max(1) * tam)?;
    let primeiro_ok = dev.alocar_de::<u32>(g.max(1))?;
    let ultimo = dev.alocar(g.max(1) * tam)?;
    let ultimo_ok = dev.alocar_de::<u32>(g.max(1))?;
    let vazio = dev.alocar(0)?;
    if g > 0 {
        let mut k = dev.kernel(&format!("{COMUM}{POR_GRUPO}"), "por_grupo", &defines)?;
        k.arg(0, g as u32)?
            .arg_buffer(1, &grupos.inicios)?
            .arg_buffer(2, ordenada.dados())?
            .arg_buffer(3, ordenada.validade().unwrap_or(&vazio))?
            .arg(4, u32::from(ordenada.validade().is_some()))?
            .arg_buffer(5, &soma)?
            .arg_buffer(6, &mn)?
            .arg_buffer(7, &mx)?
            .arg_buffer(8, &validos)?
            .arg_buffer(9, &nans)?
            .arg_buffer(10, &primeiro)?
            .arg_buffer(11, &primeiro_ok)?
            .arg_buffer(12, &ultimo)?
            .arg_buffer(13, &ultimo_ok)?;
        lancar(dev, &k, g)?;
    }
    let ini: Vec<u32> = dev.ler(&grupos.inicios, 0, g + 1)?;
    let tamanhos = ini.windows(2).map(|w| w[1] - w[0]).collect();
    macro_rules! ler_t {
        ($buf:expr) => {
            ler_como(dev, d, $buf, g)?
        };
    }
    let (min, min_i) = ler_t!(&mn);
    let (max, max_i) = ler_t!(&mx);
    let (primeiro_v, primeiro_i) = ler_t!(&primeiro);
    let (ultimo_v, ultimo_i) = ler_t!(&ultimo);
    let (soma_f, soma_u) = match acc {
        "double" => (dev.ler::<f64>(&soma, 0, g)?, vec![0; g]),
        "float" => (
            dev.ler::<f32>(&soma, 0, g)?
                .into_iter()
                .map(f64::from)
                .collect(),
            vec![0; g],
        ),
        _ => (vec![0.0; g], dev.ler::<u64>(&soma, 0, g)?),
    };
    Ok(PorGrupo {
        soma_f,
        soma_u,
        min,
        max,
        min_i,
        max_i,
        validos: dev.ler(&validos, 0, g)?,
        nans: dev.ler(&nans, 0, g)?,
        primeiro: primeiro_v,
        primeiro_i,
        primeiro_ok: dev.ler(&primeiro_ok, 0, g)?,
        ultimo: ultimo_v,
        ultimo_i,
        ultimo_ok: dev.ler(&ultimo_ok, 0, g)?,
        tamanhos,
    })
}

/// Lê `g` elementos do tipo físico `d` como f64 e como inteiro exato.
fn ler_como(dev: &Device, d: DType, buf: &Buffer, g: usize) -> Resultado<(Vec<f64>, Vec<i128>)> {
    macro_rules! le {
        ($t:ty) => {{
            let v = dev.ler::<$t>(buf, 0, g)?;
            (
                v.iter().map(|&x| x as f64).collect(),
                v.iter().map(|&x| x as i128).collect(),
            )
        }};
    }
    Ok(match d {
        DType::Bool | DType::U8 | DType::Str => le!(u8),
        DType::I8 => le!(i8),
        DType::I16 => le!(i16),
        DType::U16 => le!(u16),
        DType::I32 => le!(i32),
        DType::U32 => le!(u32),
        DType::I64 => le!(i64),
        DType::U64 => le!(u64),
        DType::F32 => {
            let v = dev.ler::<f32>(buf, 0, g)?;
            (v.iter().map(|&x| x as f64).collect(), vec![0; g])
        }
        DType::F64 => (dev.ler::<f64>(buf, 0, g)?, vec![0; g]),
    })
}

/// Índice (na entrada original) da primeira linha de cada grupo.
pub fn primeiras_linhas(dev: &Device, grupos: &Grupos) -> Resultado<Buffer> {
    let g = grupos.quantidade;
    let idx = dev.alocar_de::<u32>(g)?;
    if g == 0 {
        return Ok(idx);
    }
    // perm[inicios[i]] para cada grupo: gather de u32 sobre a permutação.
    let perm_col = Column::nova(
        DType::U32,
        grupos.linhas,
        clonar(dev, &grupos.perm, grupos.linhas * 4)?,
        None,
        0,
    );
    let primeiras = gather(dev, &perm_col, &grupos.inicios, g)?;
    dev.copiar(primeiras.dados(), 0, &idx, 0, g * 4)?;
    Ok(idx)
}

fn clonar(dev: &Device, buf: &Buffer, bytes: usize) -> Resultado<Buffer> {
    let novo = dev.alocar(bytes)?;
    if bytes > 0 {
        dev.copiar(buf, 0, &novo, 0, bytes)?;
    }
    Ok(novo)
}

/// Reordena os grupos pela ordem da primeira ocorrência na entrada
/// (`maintain_order`): devolve a permutação dos grupos (u32).
pub fn ordem_de_aparicao(dev: &Device, grupos: &Grupos) -> Resultado<Buffer> {
    let g = grupos.quantidade;
    let primeiras = primeiras_linhas(dev, grupos)?;
    let ordem = crate::ops::reorganiza::faixa(dev, 0, g)?;
    if g > 1 {
        dev.ordenar::<u32>(&primeiras, Some(&ordem), g, false)?;
    }
    Ok(ordem)
}

/// Erro padrão para chaves que a GPU não agrupa.
pub fn chave_nao_suportada(motivo: &str) -> ErroGpu {
    ErroGpu::nao_suportado(format!("chave de agrupamento não suportada: {motivo}"))
}
