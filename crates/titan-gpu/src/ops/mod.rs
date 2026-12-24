//! Kernels do executor, escritos em OpenCL C e compilados sob demanda pelo
//! cache de programas da `OpenCL::Compute` (o papel do libcudf).
//!
//! Todo kernel recebe a máscara de validade Arrow (bit `1` = válido, LSB
//! primeiro) e um `uint tem_validade`; sem nulos, a máscara é um buffer vazio
//! (ponteiro nulo no kernel) e nunca é lida.

pub mod agrupa;
pub mod junta;
pub mod ordena;
pub mod reducao;
pub mod reorganiza;

use crate::column::DType;
use crate::device::{Device, ErroGpu, Resultado};

/// Código comum a todos os kernels.
pub(crate) const COMUM: &str = r#"
#ifdef TITAN_FP64
#pragma OPENCL EXTENSION cl_khr_fp64 : enable
#endif
inline uint titan_valido(__global const uchar* m, uint i)
{
    return (m[i >> 3] >> (i & 7u)) & 1u;
}
"#;

/// Recusa `f64` em dispositivo sem `cl_khr_fp64`: a consulta cai para a CPU.
pub(crate) fn exigir_fp64(dev: &Device, dtypes: &[DType]) -> Resultado<()> {
    if !dev.info().fp64 && dtypes.contains(&DType::F64) {
        return Err(ErroGpu::nao_suportado(format!(
            "o dispositivo '{}' não tem precisão dupla (cl_khr_fp64)",
            dev.info().nome
        )));
    }
    Ok(())
}

/// Recusa colunas de texto em operações só de tipos fixos (a consulta cai
/// para a CPU).
pub(crate) fn exigir_fixo(dtypes: &[DType], operacao: &str) -> Resultado<()> {
    if dtypes.iter().any(|d| !d.is_fixo()) {
        return Err(ErroGpu::nao_suportado(format!("{operacao} sobre texto")));
    }
    Ok(())
}

/// Defines comuns: `TITAN_FP64` quando o dispositivo tem precisão dupla.
pub(crate) fn defines_base(dev: &Device) -> Vec<(&'static str, &'static str)> {
    if dev.info().fp64 {
        vec![("TITAN_FP64", "1")]
    } else {
        Vec::new()
    }
}

/// Maior valor e menor valor do tipo, em OpenCL C (identidades de mín/máx).
pub(crate) fn limites_cl(dtype: DType) -> (&'static str, &'static str) {
    match dtype {
        DType::Bool | DType::U8 | DType::Str => ("0", "UCHAR_MAX"),
        DType::I8 => ("CHAR_MIN", "CHAR_MAX"),
        DType::I16 => ("SHRT_MIN", "SHRT_MAX"),
        DType::U16 => ("0", "USHRT_MAX"),
        DType::I32 => ("INT_MIN", "INT_MAX"),
        DType::U32 => ("0", "UINT_MAX"),
        DType::I64 => ("LONG_MIN", "LONG_MAX"),
        DType::U64 => ("0", "ULONG_MAX"),
        DType::F32 | DType::F64 => ("(-INFINITY)", "INFINITY"),
    }
}
