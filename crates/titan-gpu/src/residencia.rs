//! Colunas residentes na GPU (T110): o mesmo array do Polars não é enviado
//! de novo a cada consulta.
//!
//! Os arrays do Arrow são imutáveis e compartilhados por `Arc`; a chave do
//! cache é a identidade do buffer (endereço, tamanho, máscara e dispositivo).
//! A entrada guarda um clone do array, o que mantém o buffer vivo: enquanto
//! a cópia do dispositivo está no cache, o endereço não pode ser reutilizado
//! por outros dados. Ao passar do limite, as entradas menos usadas saem.
//!
//! `TITAN_GPU_RESIDENTES_MB` define o limite (padrão: um quarto da memória do
//! dispositivo, até 2 GiB); `0` desliga o cache.

use std::collections::HashMap;
use std::sync::Mutex;

use polars_arrow::array::Array;

use crate::column::Column;
use crate::device::Device;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Chave {
    dispositivo: u64,
    dados: usize,
    offset: usize,
    len: usize,
    mascara: Option<(usize, usize)>,
    dtype: crate::DType,
}

impl Chave {
    /// `dados`: endereço do primeiro byte dos valores (ou da bitmap dos
    /// booleanos) e o offset em bits/elementos; `mascara`: endereço e offset
    /// da máscara de validade.
    pub fn nova(
        dev: &Device,
        dtype: crate::DType,
        dados: usize,
        offset: usize,
        len: usize,
        mascara: Option<(usize, usize)>,
    ) -> Chave {
        Chave {
            dispositivo: dev.id(),
            dados,
            offset,
            len,
            mascara,
            dtype,
        }
    }
}

struct Entrada {
    _origem: Box<dyn Array>,
    coluna: Column,
    bytes: usize,
    uso: u64,
}

#[derive(Default)]
struct Estado {
    entradas: HashMap<Chave, Entrada>,
    bytes: usize,
    relogio: u64,
    acertos: u64,
    faltas: u64,
}

static ESTADO: Mutex<Option<Estado>> = Mutex::new(None);

/// Limite do cache em bytes para `dev`.
fn limite(dev: &Device) -> usize {
    match std::env::var("TITAN_GPU_RESIDENTES_MB")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
    {
        Some(mb) => mb << 20,
        None => ((dev.info().memoria_global / 4) as usize).min(2 << 30),
    }
}

/// Coluna em cache para `chave`, se houver.
pub fn buscar(chave: &Chave) -> Option<Column> {
    let mut guarda = ESTADO.lock().unwrap_or_else(|e| e.into_inner());
    let estado = guarda.get_or_insert_with(Estado::default);
    estado.relogio += 1;
    let agora = estado.relogio;
    match estado.entradas.get_mut(chave) {
        Some(e) => {
            e.uso = agora;
            estado.acertos += 1;
            Some(e.coluna.clone())
        }
        None => {
            estado.faltas += 1;
            None
        }
    }
}

/// Guarda `coluna` (enviada a partir de `origem`) sob `chave`.
pub fn guardar(dev: &Device, chave: Chave, origem: Box<dyn Array>, coluna: &Column) {
    let max = limite(dev);
    let bytes = coluna.len() * coluna.dtype().tamanho() + coluna.len().div_ceil(8);
    if max == 0 || bytes > max {
        return;
    }
    let mut guarda = ESTADO.lock().unwrap_or_else(|e| e.into_inner());
    let estado = guarda.get_or_insert_with(Estado::default);
    while estado.bytes + bytes > max {
        let Some((&velha, _)) = estado.entradas.iter().min_by_key(|(_, e)| e.uso) else {
            break;
        };
        if let Some(e) = estado.entradas.remove(&velha) {
            estado.bytes -= e.bytes;
        }
    }
    estado.relogio += 1;
    let uso = estado.relogio;
    if let Some(antiga) = estado.entradas.insert(
        chave,
        Entrada {
            _origem: origem,
            coluna: coluna.clone(),
            bytes,
            uso,
        },
    ) {
        estado.bytes -= antiga.bytes;
    }
    estado.bytes += bytes;
}

/// (acertos, faltas, bytes em cache) desde o início do processo.
pub fn estatisticas() -> (u64, u64, usize) {
    let guarda = ESTADO.lock().unwrap_or_else(|e| e.into_inner());
    guarda
        .as_ref()
        .map_or((0, 0, 0), |e| (e.acertos, e.faltas, e.bytes))
}

/// Esvazia o cache (devolve a memória ao pool).
pub fn limpar() {
    let mut guarda = ESTADO.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(e) = guarda.as_mut() {
        e.entradas.clear();
        e.bytes = 0;
    }
}
