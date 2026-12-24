//! Reduções com nulos (T97): soma, média, mínimo, máximo e contagens, numa
//! passada só por coluna.
//!
//! Cada work-group reduz sua faixa em memória local e grava um parcial; os
//! parciais (no máximo [`MAX_GRUPOS`]) voltam ao host e são combinados lá. É o
//! mesmo desenho do `cub::DeviceReduce` em duas fases, com a segunda fase no
//! host porque ela tem poucas centenas de elementos.
//!
//! Semântica do Polars:
//! - nulos são ignorados; com `propagate_nulls`, um nulo torna o mín/máx nulo;
//! - a soma inclui NaN (vira NaN) e é 0 sem valores; mín e máx ignoram NaN,
//!   salvo `propagate_nans` ou coluna só de NaN;
//! - média, mín e máx sem valores válidos são nulos.
//!
//! A soma de inteiros acumula em 64 bits com wrap (como `wrapping_add`); a de
//! floats acumula em `double` quando o dispositivo tem `fp64`. A ordem das
//! somas difere da CPU, então floats batem só dentro de uma tolerância.

use crate::column::{Column, DType};
use crate::device::{Device, Resultado};
use crate::ops::{COMUM, defines_base, exigir_fixo, exigir_fp64, limites_cl};

/// Limite de parciais por redução (e de work-groups lançados).
pub const MAX_GRUPOS: usize = 256;

const FONTE: &str = r#"
__kernel void estatisticas(__global const T* x, __global const uchar* validade,
                           uint n, uint tem_validade,
                           __global ACC* p_soma, __global T* p_min,
                           __global T* p_max, __global uint* p_validos,
                           __global uint* p_nans,
                           __local ACC* l_soma, __local T* l_min,
                           __local T* l_max, __local uint* l_validos,
                           __local uint* l_nans)
{
    const uint lid = get_local_id(0);
    ACC soma = (ACC)0;
    T mn = T_MAIOR, mx = T_MENOR;
    uint validos = 0, nans = 0;
    for (uint i = get_global_id(0); i < n; i += get_global_size(0)) {
        if (tem_validade && !titan_valido(validade, i)) continue;
        const T v = x[i];
        validos++;
        soma += CONVERTE(v);
#if IS_FLOAT
        if (isnan(v)) { nans++; continue; }
#endif
        mn = v < mn ? v : mn;
        mx = v > mx ? v : mx;
    }
    l_soma[lid] = soma; l_min[lid] = mn; l_max[lid] = mx;
    l_validos[lid] = validos; l_nans[lid] = nans;
    barrier(CLK_LOCAL_MEM_FENCE);
    for (uint d = get_local_size(0) >> 1; d > 0; d >>= 1) {
        if (lid < d) {
            l_soma[lid] += l_soma[lid + d];
            l_min[lid] = l_min[lid + d] < l_min[lid] ? l_min[lid + d] : l_min[lid];
            l_max[lid] = l_max[lid + d] > l_max[lid] ? l_max[lid + d] : l_max[lid];
            l_validos[lid] += l_validos[lid + d];
            l_nans[lid] += l_nans[lid + d];
        }
        barrier(CLK_LOCAL_MEM_FENCE);
    }
    if (lid == 0) {
        const uint g = get_group_id(0);
        p_soma[g] = l_soma[0]; p_min[g] = l_min[0]; p_max[g] = l_max[0];
        p_validos[g] = l_validos[0]; p_nans[g] = l_nans[0];
    }
}
"#;

/// Um valor escalar vindo do dispositivo, no domínio do tipo da coluna.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Valor {
    I(i64),
    U(u64),
    F(f64),
}

impl Valor {
    pub fn como_f64(self) -> f64 {
        match self {
            Valor::I(v) => v as f64,
            Valor::U(v) => v as f64,
            Valor::F(v) => v,
        }
    }
}

/// Resultado bruto da passada de estatísticas sobre uma coluna.
#[derive(Clone, Copy, Debug)]
pub struct Estatisticas {
    pub len: usize,
    pub nulos: usize,
    /// Valores válidos (incluindo NaN).
    pub validos: u64,
    pub nans: u64,
    /// Soma dos válidos: `I`/`U` com wrap em 64 bits para inteiros e bool,
    /// `F` para floats.
    pub soma: Valor,
    /// Mínimo e máximo dos válidos que não são NaN (`None` se não houver).
    pub min: Option<Valor>,
    pub max: Option<Valor>,
}

impl Estatisticas {
    /// Soma no sentido do Polars (0 sem valores).
    pub fn soma(&self) -> Valor {
        self.soma
    }

    /// Média dos válidos; `None` sem valores.
    pub fn media(&self) -> Option<f64> {
        (self.validos > 0).then(|| self.soma.como_f64() / self.validos as f64)
    }

    /// Mínimo no sentido do Polars; `None` é nulo.
    pub fn minimo(&self, propagate_nans: bool, propagate_nulls: bool) -> Option<Valor> {
        self.extremo(self.min, propagate_nans, propagate_nulls)
    }

    /// Máximo no sentido do Polars; `None` é nulo.
    pub fn maximo(&self, propagate_nans: bool, propagate_nulls: bool) -> Option<Valor> {
        self.extremo(self.max, propagate_nans, propagate_nulls)
    }

    fn extremo(&self, v: Option<Valor>, nans: bool, nulls: bool) -> Option<Valor> {
        if nulls && self.nulos > 0 {
            return None;
        }
        if self.nans > 0 && (nans || v.is_none()) {
            return Some(Valor::F(f64::NAN));
        }
        v
    }

    /// `count()`: válidos, ou todas as linhas com `include_nulls`.
    pub fn contagem(&self, include_nulls: bool) -> u64 {
        if include_nulls {
            self.len as u64
        } else {
            self.len as u64 - self.nulos as u64
        }
    }
}

/// Acumulador da soma em OpenCL C e no host.
fn acumulador(dev: &Device, dtype: DType) -> (&'static str, &'static str) {
    match dtype {
        DType::F64 => ("double", "(double)(v)"),
        DType::F32 if dev.info().fp64 => ("double", "(double)(v)"),
        DType::F32 => ("float", "(v)"),
        // Com sinal: estende o sinal em 64 bits e soma sem sinal (wrap
        // definido em OpenCL C, ao contrário do overflow com sinal).
        DType::I8 | DType::I16 | DType::I32 | DType::I64 => ("ulong", "(ulong)(long)(v)"),
        DType::Bool | DType::U8 | DType::U16 | DType::U32 | DType::U64 | DType::Str => {
            ("ulong", "(ulong)(v)")
        }
    }
}

/// Calcula as [`Estatisticas`] de `coluna` no dispositivo.
pub fn estatisticas(dev: &Device, coluna: &Column) -> Resultado<Estatisticas> {
    exigir_fixo(&[coluna.dtype()], "agregação")?;
    exigir_fp64(dev, &[coluna.dtype()])?;
    let dtype = coluna.dtype();
    let n = coluna.len();
    if n > u32::MAX as usize >> 1 {
        return Err(crate::ErroGpu::nao_suportado(
            "coluna com mais de 2^31-1 linhas",
        ));
    }
    let (acc, converte) = acumulador(dev, dtype);
    let (menor, maior) = limites_cl(dtype);
    let mut defines = defines_base(dev);
    defines.extend([
        ("T", dtype.nome_cl()),
        ("ACC", acc),
        ("CONVERTE(v)", converte),
        ("T_MENOR", menor),
        ("T_MAIOR", maior),
        ("IS_FLOAT", if dtype.is_float() { "1" } else { "0" }),
    ]);
    let fonte = format!("{COMUM}{FONTE}");
    let mut k = dev.kernel(&fonte, "estatisticas", &defines)?;
    let wg = dev.tamanho_grupo(&k, 256)?;
    let grupos = n.div_ceil(wg).clamp(1, MAX_GRUPOS);
    let acc_bytes = if acc == "float" { 4 } else { 8 };
    let tam = dtype.tamanho();

    let p_soma = dev.alocar(grupos * acc_bytes)?;
    let p_min = dev.alocar(grupos * tam)?;
    let p_max = dev.alocar(grupos * tam)?;
    let p_validos = dev.alocar_de::<u32>(grupos)?;
    let p_nans = dev.alocar_de::<u32>(grupos)?;
    let vazio;
    let validade = match coluna.validade() {
        Some(v) => v,
        None => {
            vazio = dev.alocar(0)?;
            &vazio
        }
    };
    k.arg_buffer(0, coluna.dados())?
        .arg_buffer(1, validade)?
        .arg(2, n as u32)?
        .arg(3, u32::from(coluna.validade().is_some()))?
        .arg_buffer(4, &p_soma)?
        .arg_buffer(5, &p_min)?
        .arg_buffer(6, &p_max)?
        .arg_buffer(7, &p_validos)?
        .arg_buffer(8, &p_nans)?
        .arg_local(9, wg * acc_bytes)?
        .arg_local(10, wg * tam)?
        .arg_local(11, wg * tam)?
        .arg_local(12, wg * 4)?
        .arg_local(13, wg * 4)?;
    dev.lancar(&k, grupos * wg, wg)?;

    let validos: u64 = dev
        .ler::<u32>(&p_validos, 0, grupos)?
        .iter()
        .map(|&v| v as u64)
        .sum();
    let nans: u64 = dev
        .ler::<u32>(&p_nans, 0, grupos)?
        .iter()
        .map(|&v| v as u64)
        .sum();
    let soma = match acc {
        "double" => Valor::F(dev.ler::<f64>(&p_soma, 0, grupos)?.iter().sum()),
        "float" => Valor::F(
            dev.ler::<f32>(&p_soma, 0, grupos)?
                .iter()
                .map(|&v| v as f64)
                .sum(),
        ),
        _ => {
            let total = dev
                .ler::<u64>(&p_soma, 0, grupos)?
                .iter()
                .fold(0u64, |a, &b| a.wrapping_add(b));
            if dtype.is_signed() {
                Valor::I(total as i64)
            } else {
                Valor::U(total)
            }
        }
    };
    let (min, max) = extremos(dev, dtype, &p_min, &p_max, grupos)?;
    let tem_extremo = validos > nans;
    Ok(Estatisticas {
        len: n,
        nulos: coluna.nulos(),
        validos,
        nans,
        soma,
        min: if tem_extremo { Some(min) } else { None },
        max: if tem_extremo { Some(max) } else { None },
    })
}

/// Combina no host os parciais de mín/máx, lendo no tipo físico da coluna.
fn extremos(
    dev: &Device,
    dtype: DType,
    p_min: &crate::Buffer,
    p_max: &crate::Buffer,
    grupos: usize,
) -> Resultado<(Valor, Valor)> {
    macro_rules! combina {
        ($t:ty, $var:ident, $conv:ty) => {{
            let mins = dev.ler::<$t>(p_min, 0, grupos)?;
            let maxs = dev.ler::<$t>(p_max, 0, grupos)?;
            let mn = mins.into_iter().fold(None::<$t>, |a, b| match a {
                Some(a) if a <= b => Some(a),
                _ => Some(b),
            });
            let mx = maxs.into_iter().fold(None::<$t>, |a, b| match a {
                Some(a) if a >= b => Some(a),
                _ => Some(b),
            });
            (
                Valor::$var(mn.unwrap() as $conv),
                Valor::$var(mx.unwrap() as $conv),
            )
        }};
    }
    Ok(match dtype {
        DType::Bool | DType::U8 | DType::Str => combina!(u8, U, u64),
        DType::U16 => combina!(u16, U, u64),
        DType::U32 => combina!(u32, U, u64),
        DType::U64 => combina!(u64, U, u64),
        DType::I8 => combina!(i8, I, i64),
        DType::I16 => combina!(i16, I, i64),
        DType::I32 => combina!(i32, I, i64),
        DType::I64 => combina!(i64, I, i64),
        DType::F32 => combina!(f32, F, f64),
        DType::F64 => combina!(f64, F, f64),
    })
}
