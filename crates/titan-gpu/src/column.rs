//! Colunas na memória do dispositivo: o `Column` do cudf_polars
//! (`containers/column.py`) em Rust.
//!
//! Uma [`Column`] é imutável e barata de clonar (os buffers ficam em `Arc`).
//! Os dados ficam contíguos, um elemento por posição, no tipo físico do
//! [`DType`]. Os nulos seguem o Arrow: um bit por linha, LSB primeiro, `1` =
//! válido, `ceil(len / 8)` bytes, e `None` quando não há nenhum nulo.
//! Booleanos ocupam um byte por linha (0 ou 1), porque kernels endereçam
//! bytes, não bits.

use std::sync::Arc;

use polars::prelude::{
    BooleanChunked, ChunkedArray, DataFrame, DataType, Float32Type, Float64Type, Int8Type,
    Int16Type, Int32Type, Int64Type, IntoColumn, IntoSeries, NamedFrom, PlSmallStr,
    PolarsNumericType, Series, StringChunked, UInt8Type, UInt16Type, UInt32Type, UInt64Type,
};
use polars_arrow::array::{Array, BooleanArray};
use polars_arrow::bitmap::Bitmap;
use polars_arrow::datatypes::ArrowDataType;

use crate::device::{Buffer, Device, Elemento, ErroGpu, Resultado};
use crate::residencia;

/// Tipos de coluna que a GPU representa. O resto (strings, datas, listas…)
/// é `NaoSuportado` e a consulta cai para a CPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DType {
    Bool,
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
    /// Texto UTF-8: bytes contíguos em `dados` e offsets `u32` (`len + 1`)
    /// em [`Column::offsets`].
    Str,
}

impl DType {
    /// Converte o dtype do Polars, se a GPU o representa.
    pub fn de_polars(dtype: &DataType) -> Option<DType> {
        Some(match dtype {
            DataType::Boolean => DType::Bool,
            DataType::Int8 => DType::I8,
            DataType::Int16 => DType::I16,
            DataType::Int32 => DType::I32,
            DataType::Int64 => DType::I64,
            DataType::UInt8 => DType::U8,
            DataType::UInt16 => DType::U16,
            DataType::UInt32 => DType::U32,
            DataType::UInt64 => DType::U64,
            DataType::Float32 => DType::F32,
            DataType::Float64 => DType::F64,
            DataType::String => DType::Str,
            _ => return None,
        })
    }

    pub fn para_polars(self) -> DataType {
        match self {
            DType::Bool => DataType::Boolean,
            DType::I8 => DataType::Int8,
            DType::I16 => DataType::Int16,
            DType::I32 => DataType::Int32,
            DType::I64 => DataType::Int64,
            DType::U8 => DataType::UInt8,
            DType::U16 => DataType::UInt16,
            DType::U32 => DataType::UInt32,
            DType::U64 => DataType::UInt64,
            DType::F32 => DataType::Float32,
            DType::F64 => DataType::Float64,
            DType::Str => DataType::String,
        }
    }

    /// Nome do tipo físico em OpenCL C.
    pub fn nome_cl(self) -> &'static str {
        match self {
            DType::Bool | DType::U8 | DType::Str => "uchar",
            DType::I8 => "char",
            DType::I16 => "short",
            DType::U16 => "ushort",
            DType::I32 => "int",
            DType::U32 => "uint",
            DType::I64 => "long",
            DType::U64 => "ulong",
            DType::F32 => "float",
            DType::F64 => "double",
        }
    }

    /// Bytes por elemento na memória do dispositivo (para `Str`, 1: o
    /// tamanho de cada byte do texto).
    pub fn tamanho(self) -> usize {
        match self {
            DType::Bool | DType::I8 | DType::U8 | DType::Str => 1,
            DType::I16 | DType::U16 => 2,
            DType::I32 | DType::U32 | DType::F32 => 4,
            DType::I64 | DType::U64 | DType::F64 => 8,
        }
    }

    pub fn is_float(self) -> bool {
        matches!(self, DType::F32 | DType::F64)
    }

    pub fn is_inteiro(self) -> bool {
        !self.is_float() && !matches!(self, DType::Bool | DType::Str)
    }

    /// Tipos de tamanho fixo (todos menos texto).
    pub fn is_fixo(self) -> bool {
        self != DType::Str
    }

    pub fn is_signed(self) -> bool {
        matches!(
            self,
            DType::I8 | DType::I16 | DType::I32 | DType::I64 | DType::F32 | DType::F64
        )
    }
}

/// O que se sabe sobre a ordem dos valores válidos (flag do cudf_polars,
/// usada para atalhos como mín/máx sem varrer a coluna).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Ordenacao {
    #[default]
    Desconhecida,
    Crescente,
    Decrescente,
}

/// Coluna imutável na memória do dispositivo.
#[derive(Clone, Debug)]
pub struct Column {
    dtype: DType,
    len: usize,
    dados: Arc<Buffer>,
    /// Offsets `u32` (`len + 1`) das colunas de texto.
    offsets: Option<Arc<Buffer>>,
    validade: Option<Arc<Buffer>>,
    nulos: usize,
    ordenacao: Ordenacao,
}

/// Bytes de uma máscara de validade de `len` linhas.
pub fn bytes_mascara(len: usize) -> usize {
    len.div_ceil(8)
}

impl Column {
    /// Monta uma coluna a partir de buffers já no dispositivo. `validade`
    /// deve ter [`bytes_mascara`]`(len)` bytes e `nulos` deve bater com ela.
    pub fn nova(
        dtype: DType,
        len: usize,
        dados: Buffer,
        validade: Option<Buffer>,
        nulos: usize,
    ) -> Column {
        debug_assert!(dtype == DType::Str || dados.bytes() >= len * dtype.tamanho());
        let validade = if nulos == 0 {
            None
        } else {
            validade.map(Arc::new)
        };
        Column {
            dtype,
            len,
            dados: Arc::new(dados),
            offsets: None,
            validade,
            nulos,
            ordenacao: Ordenacao::Desconhecida,
        }
    }

    /// Coluna de texto: `bytes` com o conteúdo e `offsets` (`len + 1`, u32).
    pub fn nova_texto(
        len: usize,
        bytes: Buffer,
        offsets: Buffer,
        validade: Option<Buffer>,
        nulos: usize,
    ) -> Column {
        let mut c = Column::nova(DType::Str, len, bytes, validade, nulos);
        c.offsets = Some(Arc::new(offsets));
        c
    }

    /// Offsets de uma coluna de texto.
    pub fn offsets(&self) -> Option<&Buffer> {
        self.offsets.as_deref()
    }

    pub fn com_ordenacao(mut self, ordenacao: Ordenacao) -> Column {
        self.ordenacao = ordenacao;
        self
    }

    pub fn dtype(&self) -> DType {
        self.dtype
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn dados(&self) -> &Buffer {
        &self.dados
    }
    pub fn validade(&self) -> Option<&Buffer> {
        self.validade.as_deref()
    }
    pub fn nulos(&self) -> usize {
        self.nulos
    }
    pub fn ordenacao(&self) -> Ordenacao {
        self.ordenacao
    }

    /// Envia uma `Series` do Polars para o dispositivo. Tipos que a GPU não
    /// representa devolvem `NaoSuportado`.
    pub fn de_series(dev: &Device, serie: &Series) -> Resultado<Column> {
        let dtype = DType::de_polars(serie.dtype()).ok_or_else(|| {
            ErroGpu::nao_suportado(format!(
                "coluna '{}' do tipo {} não é representada na GPU",
                serie.name(),
                serie.dtype()
            ))
        })?;
        let ordenacao = match serie.is_sorted_flag() {
            polars::series::IsSorted::Ascending => Ordenacao::Crescente,
            polars::series::IsSorted::Descending => Ordenacao::Decrescente,
            polars::series::IsSorted::Not => Ordenacao::Desconhecida,
        };
        let coluna = match dtype {
            DType::Bool => enviar_bool(dev, serie.bool().map_err(erro_polars)?),
            DType::I8 => enviar_num::<Int8Type>(dev, dtype, serie.i8().map_err(erro_polars)?),
            DType::I16 => enviar_num::<Int16Type>(dev, dtype, serie.i16().map_err(erro_polars)?),
            DType::I32 => enviar_num::<Int32Type>(dev, dtype, serie.i32().map_err(erro_polars)?),
            DType::I64 => enviar_num::<Int64Type>(dev, dtype, serie.i64().map_err(erro_polars)?),
            DType::U8 => enviar_num::<UInt8Type>(dev, dtype, serie.u8().map_err(erro_polars)?),
            DType::U16 => enviar_num::<UInt16Type>(dev, dtype, serie.u16().map_err(erro_polars)?),
            DType::U32 => enviar_num::<UInt32Type>(dev, dtype, serie.u32().map_err(erro_polars)?),
            DType::U64 => enviar_num::<UInt64Type>(dev, dtype, serie.u64().map_err(erro_polars)?),
            DType::F32 => enviar_num::<Float32Type>(dev, dtype, serie.f32().map_err(erro_polars)?),
            DType::F64 => enviar_num::<Float64Type>(dev, dtype, serie.f64().map_err(erro_polars)?),
            DType::Str => enviar_texto(dev, serie.str().map_err(erro_polars)?),
        }?;
        Ok(coluna.com_ordenacao(ordenacao))
    }

    /// Traz a coluna de volta como `Series` chamada `nome`.
    pub fn para_series(&self, dev: &Device, nome: PlSmallStr) -> Resultado<Series> {
        let validade = self.baixar_validade(dev)?;
        let serie = match self.dtype {
            DType::Bool => {
                let bytes: Vec<u8> = dev.ler(&self.dados, 0, self.len)?;
                let valores: Bitmap = bytes.iter().map(|&b| b != 0).collect();
                let arr = BooleanArray::new(ArrowDataType::Boolean, valores, validade);
                BooleanChunked::with_chunk(nome, arr).into_series()
            }
            DType::I8 => baixar_num::<Int8Type>(dev, self, nome, validade)?,
            DType::I16 => baixar_num::<Int16Type>(dev, self, nome, validade)?,
            DType::I32 => baixar_num::<Int32Type>(dev, self, nome, validade)?,
            DType::I64 => baixar_num::<Int64Type>(dev, self, nome, validade)?,
            DType::U8 => baixar_num::<UInt8Type>(dev, self, nome, validade)?,
            DType::U16 => baixar_num::<UInt16Type>(dev, self, nome, validade)?,
            DType::U32 => baixar_num::<UInt32Type>(dev, self, nome, validade)?,
            DType::U64 => baixar_num::<UInt64Type>(dev, self, nome, validade)?,
            DType::F32 => baixar_num::<Float32Type>(dev, self, nome, validade)?,
            DType::F64 => baixar_num::<Float64Type>(dev, self, nome, validade)?,
            DType::Str => baixar_texto(dev, self, nome, validade)?,
        };
        Ok(serie)
    }

    /// Máscara de validade no host, ou `None` sem nulos.
    pub fn baixar_validade(&self, dev: &Device) -> Resultado<Option<Bitmap>> {
        match &self.validade {
            None => Ok(None),
            Some(buf) => {
                let bytes: Vec<u8> = dev.ler(buf, 0, bytes_mascara(self.len))?;
                Ok(Some(Bitmap::from_u8_vec(bytes, self.len)))
            }
        }
    }
}

fn erro_polars(e: polars::prelude::PolarsError) -> ErroGpu {
    ErroGpu::nao_suportado(e.to_string())
}

/// Bytes da máscara alinhados no bit 0. O Arrow permite máscara com offset
/// (coluna fatiada); nesse caso ela é reconstruída a partir do bit `offset`.
fn mascara_alinhada(validade: Option<&Bitmap>) -> Option<(Vec<u8>, usize)> {
    let mascara = validade?;
    let nulos = mascara.unset_bits();
    if nulos == 0 {
        return None;
    }
    let (bytes, offset, len) = mascara.as_slice();
    let alinhada = if offset == 0 {
        bytes[..bytes_mascara(len)].to_vec()
    } else {
        let reconstruida: Bitmap = mascara.iter().collect();
        let (b, _, l) = reconstruida.as_slice();
        b[..bytes_mascara(l)].to_vec()
    };
    Some((alinhada, nulos))
}

fn enviar_validade(dev: &Device, validade: Option<&Bitmap>) -> Resultado<(Option<Buffer>, usize)> {
    match mascara_alinhada(validade) {
        None => Ok((None, 0)),
        Some((bytes, nulos)) => Ok((Some(dev.enviar(&bytes)?), nulos)),
    }
}

/// Identidade da máscara de validade para a chave do cache de residência.
fn id_mascara(validade: Option<&Bitmap>) -> Option<(usize, usize)> {
    validade.map(|m| {
        let (bytes, offset, _) = m.as_slice();
        (bytes.as_ptr() as usize, offset)
    })
}

fn enviar_num<T>(dev: &Device, dtype: DType, ca: &ChunkedArray<T>) -> Resultado<Column>
where
    T: PolarsNumericType,
    T::Native: Elemento,
{
    // Só arrays de um chunk entram no cache: um rechunk cria memória nova a
    // cada chamada, e a identidade não se repetiria.
    let um_chunk = ca.chunks().len() == 1;
    let ca = ca.rechunk();
    let arr = ca.downcast_as_array();
    let chave = residencia::Chave::nova(
        dev,
        dtype,
        arr.values().as_slice().as_ptr() as usize,
        0,
        arr.len(),
        id_mascara(arr.validity()),
    );
    if um_chunk && let Some(c) = residencia::buscar(&chave) {
        return Ok(c);
    }
    let dados = dev.enviar(arr.values().as_slice())?;
    let (validade, nulos) = enviar_validade(dev, arr.validity())?;
    let coluna = Column::nova(dtype, arr.len(), dados, validade, nulos);
    if um_chunk {
        residencia::guardar(dev, chave, arr.to_boxed(), &coluna);
    }
    Ok(coluna)
}

fn enviar_bool(dev: &Device, ca: &BooleanChunked) -> Resultado<Column> {
    let um_chunk = ca.chunks().len() == 1;
    let ca = ca.rechunk();
    let arr = ca.downcast_as_array();
    let (valores, offset, _) = arr.values().as_slice();
    let chave = residencia::Chave::nova(
        dev,
        DType::Bool,
        valores.as_ptr() as usize,
        offset,
        arr.len(),
        id_mascara(arr.validity()),
    );
    if um_chunk && let Some(c) = residencia::buscar(&chave) {
        return Ok(c);
    }
    let bytes: Vec<u8> = arr.values().iter().map(u8::from).collect();
    let dados = dev.enviar(&bytes)?;
    let (validade, nulos) = enviar_validade(dev, arr.validity())?;
    let coluna = Column::nova(DType::Bool, arr.len(), dados, validade, nulos);
    if um_chunk {
        residencia::guardar(dev, chave, arr.to_boxed(), &coluna);
    }
    Ok(coluna)
}

fn baixar_num<T>(
    dev: &Device,
    coluna: &Column,
    nome: PlSmallStr,
    validade: Option<Bitmap>,
) -> Resultado<Series>
where
    T: PolarsNumericType,
    T::Native: Elemento,
{
    let valores: Vec<T::Native> = dev.ler(coluna.dados(), 0, coluna.len())?;
    let ca = ChunkedArray::<T>::from_vec_validity(nome, valores, validade);
    Ok(ca.into_series())
}

/// Texto: os bytes de todas as linhas em sequência e os offsets. Linhas
/// nulas ficam vazias.
fn enviar_texto(dev: &Device, ca: &StringChunked) -> Resultado<Column> {
    let total: usize = ca.iter().map(|v| v.map_or(0, str::len)).sum();
    if total > u32::MAX as usize {
        return Err(ErroGpu::nao_suportado("coluna de texto com mais de 4 GiB"));
    }
    let mut bytes = Vec::with_capacity(total);
    let mut offsets = Vec::with_capacity(ca.len() + 1);
    offsets.push(0u32);
    for v in ca.iter() {
        if let Some(t) = v {
            bytes.extend_from_slice(t.as_bytes());
        }
        offsets.push(bytes.len() as u32);
    }
    let ca = ca.rechunk();
    let arr = ca.downcast_as_array();
    let dados = dev.enviar(&bytes)?;
    let offs = dev.enviar(&offsets)?;
    let (validade, nulos) = enviar_validade(dev, arr.validity())?;
    Ok(Column::nova_texto(arr.len(), dados, offs, validade, nulos))
}

fn baixar_texto(
    dev: &Device,
    coluna: &Column,
    nome: PlSmallStr,
    validade: Option<Bitmap>,
) -> Resultado<Series> {
    let n = coluna.len();
    let offsets: Vec<u32> = match coluna.offsets() {
        Some(o) => dev.ler(o, 0, n + 1)?,
        None => vec![0; n + 1],
    };
    let total = offsets[n] as usize;
    let bytes: Vec<u8> = dev.ler(coluna.dados(), 0, total)?;
    let texto = std::str::from_utf8(&bytes)
        .map_err(|_| ErroGpu::novo(crate::TipoErro::Interno, "texto inválido vindo da GPU"))?;
    let valores: Vec<Option<&str>> = (0..n)
        .map(|i| {
            let ok = validade.as_ref().is_none_or(|m| m.get_bit(i));
            ok.then(|| &texto[offsets[i] as usize..offsets[i + 1] as usize])
        })
        .collect();
    Ok(Series::new(nome, valores))
}

/// Conjunto de colunas nomeadas, todas com o mesmo número de linhas: o
/// `DataFrame` do lado do dispositivo.
#[derive(Clone, Debug, Default)]
pub struct Table {
    pub colunas: Vec<(PlSmallStr, Column)>,
}

impl Table {
    pub fn altura(&self) -> usize {
        self.colunas.first().map_or(0, |(_, c)| c.len())
    }

    pub fn coluna(&self, nome: &str) -> Option<&Column> {
        self.colunas.iter().find(|(n, _)| n == nome).map(|(_, c)| c)
    }

    /// Envia as colunas `nomes` de `df` (todas, com `None`).
    pub fn de_dataframe(
        dev: &Device,
        df: &DataFrame,
        nomes: Option<&[PlSmallStr]>,
    ) -> Resultado<Table> {
        let mut colunas = Vec::new();
        for col in df.columns() {
            if nomes.is_some_and(|ns| !ns.contains(col.name())) {
                continue;
            }
            let serie = col.as_materialized_series();
            colunas.push((col.name().clone(), Column::de_series(dev, serie)?));
        }
        Ok(Table { colunas })
    }

    pub fn para_dataframe(&self, dev: &Device) -> Resultado<DataFrame> {
        let colunas = self
            .colunas
            .iter()
            .map(|(nome, c)| Ok(c.para_series(dev, nome.clone())?.into_column()))
            .collect::<Resultado<Vec<_>>>()?;
        DataFrame::new(self.altura(), colunas).map_err(erro_polars)
    }
}
