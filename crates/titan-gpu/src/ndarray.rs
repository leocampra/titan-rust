//! Arrays numéricos densos na GPU, no espírito do NumPy (T112): vetores e
//! matrizes (linha a linha) sobre a mesma memória do dispositivo que as
//! colunas do DataFrame.
//!
//! Operações elemento a elemento passam pelo compilador de expressões
//! ([`crate::expr`]), com a mesma semântica de inteiros e floats das colunas;
//! as reduções usam [`crate::ops::reducao`]. `matmul` e `transpor` têm
//! kernels próprios, com tiles em memória local.
//!
//! Promoção de tipos como no NumPy, simplificada: misturando float e inteiro
//! (ou floats de tamanhos diferentes) o resultado é `f64`; inteiros de mesmo
//! sinal vão para o maior; com sinais diferentes, `i64`.

use std::sync::Arc;

use crate::column::{Column, DType, Table};
use crate::device::{Buffer, Device, Elemento, ErroGpu, Resultado, TipoErro};
use crate::expr::{Expr, Lit, No, Op, Overflow, Unaria, avaliar};
use crate::ops::reducao::{Valor, estatisticas};
use crate::ops::{COMUM, defines_base, exigir_fp64};

/// Array denso de uma ou duas dimensões.
#[derive(Clone, Debug)]
pub struct Array {
    dtype: DType,
    forma: Vec<usize>,
    dados: Arc<Buffer>,
}

fn invalido(msg: impl Into<String>) -> ErroGpu {
    ErroGpu::novo(TipoErro::ArgumentoInvalido, msg)
}

fn tipo_de<T: Elemento>() -> Resultado<DType> {
    Ok(match T::NOME_CL {
        "char" => DType::I8,
        "uchar" => DType::U8,
        "short" => DType::I16,
        "ushort" => DType::U16,
        "int" => DType::I32,
        "uint" => DType::U32,
        "long" => DType::I64,
        "ulong" => DType::U64,
        "float" => DType::F32,
        "double" => DType::F64,
        outro => return Err(invalido(format!("tipo {outro} sem dtype"))),
    })
}

/// Tipo do resultado de uma operação entre `a` e `b`.
pub fn promover(a: DType, b: DType) -> DType {
    if a == b {
        return a;
    }
    if a.is_float() || b.is_float() {
        return DType::F64;
    }
    if a.is_signed() == b.is_signed() {
        return if a.tamanho() >= b.tamanho() { a } else { b };
    }
    DType::I64
}

impl Array {
    /// Elementos.
    pub fn len(&self) -> usize {
        self.forma.iter().product()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn dtype(&self) -> DType {
        self.dtype
    }

    pub fn forma(&self) -> &[usize] {
        &self.forma
    }

    fn checar_forma(forma: &[usize]) -> Resultado<()> {
        if forma.is_empty() || forma.len() > 2 {
            return Err(invalido("array precisa de 1 ou 2 dimensões"));
        }
        Ok(())
    }

    /// Copia `dados` (linha a linha) para o dispositivo com a `forma` dada.
    pub fn de_slice<T: Elemento>(dev: &Device, dados: &[T], forma: &[usize]) -> Resultado<Array> {
        Self::checar_forma(forma)?;
        if forma.iter().product::<usize>() != dados.len() {
            return Err(invalido(format!(
                "forma {forma:?} não tem {} elementos",
                dados.len()
            )));
        }
        let dtype = tipo_de::<T>()?;
        exigir_fp64(dev, &[dtype])?;
        Ok(Array {
            dtype,
            forma: forma.to_vec(),
            dados: Arc::new(dev.enviar(dados)?),
        })
    }

    /// Vetor com `dados`.
    pub fn vetor<T: Elemento>(dev: &Device, dados: &[T]) -> Resultado<Array> {
        Self::de_slice(dev, dados, &[dados.len()])
    }

    /// Array cheio de `valor`.
    pub fn cheio<T: Elemento>(dev: &Device, forma: &[usize], valor: T) -> Resultado<Array> {
        Self::checar_forma(forma)?;
        let dtype = tipo_de::<T>()?;
        exigir_fp64(dev, &[dtype])?;
        let n: usize = forma.iter().product();
        let buf = dev.alocar_de::<T>(n)?;
        if n > 0 {
            dev.preencher(&buf, n, valor)?;
        }
        Ok(Array {
            dtype,
            forma: forma.to_vec(),
            dados: Arc::new(buf),
        })
    }

    /// `0, 1, ..., n - 1` (como `numpy.arange`).
    pub fn faixa<T: Elemento + From<u8>>(dev: &Device, n: usize) -> Resultado<Array> {
        let dtype = tipo_de::<T>()?;
        exigir_fp64(dev, &[dtype])?;
        let buf = dev.alocar_de::<T>(n)?;
        if n > 0 {
            dev.sequencia(&buf, n, T::from(0), T::from(1))?;
        }
        Ok(Array {
            dtype,
            forma: vec![n],
            dados: Arc::new(buf),
        })
    }

    /// Lê um array binário cru (como `numpy.fromfile`): elementos de `T`,
    /// linha a linha, direto do arquivo para o dispositivo.
    pub fn de_arquivo<T: Elemento>(
        dev: &Device,
        caminho: &str,
        forma: &[usize],
    ) -> Resultado<Array> {
        Self::checar_forma(forma)?;
        let dtype = tipo_de::<T>()?;
        exigir_fp64(dev, &[dtype])?;
        let bytes = forma.iter().product::<usize>() * size_of::<T>();
        let (buf, lidos) = dev.ler_arquivo(caminho, 0, bytes)?;
        if lidos != bytes {
            return Err(invalido(format!(
                "'{caminho}' tem {lidos} bytes, a forma {forma:?} pede {bytes}"
            )));
        }
        Ok(Array {
            dtype,
            forma: forma.to_vec(),
            dados: Arc::new(buf),
        })
    }

    /// Grava os elementos crus no arquivo (como `ndarray.tofile`).
    pub fn para_arquivo(&self, dev: &Device, caminho: &str) -> Resultado<()> {
        let bytes = self.len() * self.dtype.tamanho();
        dev.gravar_arquivo(caminho, &self.dados, bytes, 0, true)?;
        Ok(())
    }

    /// Traz os elementos de volta, linha a linha.
    pub fn para_vec<T: Elemento>(&self, dev: &Device) -> Resultado<Vec<T>> {
        if tipo_de::<T>()? != self.dtype {
            return Err(invalido(format!(
                "array é {:?}, não {}",
                self.dtype,
                T::NOME_CL
            )));
        }
        dev.ler(&self.dados, 0, self.len())
    }

    /// Mesmo conteúdo com outra forma (sem cópia).
    pub fn remodelar(&self, forma: &[usize]) -> Resultado<Array> {
        Self::checar_forma(forma)?;
        if forma.iter().product::<usize>() != self.len() {
            return Err(invalido(format!(
                "não dá para remodelar {:?} em {forma:?}",
                self.forma
            )));
        }
        Ok(Array {
            forma: forma.to_vec(),
            ..self.clone()
        })
    }

    /// Vista como coluna (sem nulos), para usar o executor de colunas.
    pub fn como_coluna(&self, dev: &Device) -> Resultado<Column> {
        let bytes = self.len() * self.dtype.tamanho();
        let copia = dev.alocar(bytes)?;
        if bytes > 0 {
            dev.copiar(&self.dados, 0, &copia, 0, bytes)?;
        }
        Ok(Column::nova(self.dtype, self.len(), copia, None, 0))
    }

    /// Array a partir de uma coluna sem nulos.
    pub fn de_coluna(coluna: &Column, dev: &Device) -> Resultado<Array> {
        if coluna.nulos() > 0 {
            return Err(invalido("coluna com nulos não vira array"));
        }
        if !coluna.dtype().is_fixo() || coluna.dtype() == DType::Bool {
            return Err(invalido("só colunas numéricas viram array"));
        }
        let bytes = coluna.len() * coluna.dtype().tamanho();
        let copia = dev.alocar(bytes)?;
        if bytes > 0 {
            dev.copiar(coluna.dados(), 0, &copia, 0, bytes)?;
        }
        Ok(Array {
            dtype: coluna.dtype(),
            forma: vec![coluna.len()],
            dados: Arc::new(copia),
        })
    }

    fn tabela(&self, outro: Option<&Array>, dev: &Device) -> Resultado<Table> {
        let mut colunas = vec![("a".into(), self.como_coluna(dev)?)];
        if let Some(b) = outro {
            colunas.push(("b".into(), b.como_coluna(dev)?));
        }
        Ok(Table { colunas })
    }

    fn de_resultado(&self, coluna: Column, dev: &Device) -> Resultado<Array> {
        let mut a = Array::de_coluna(&coluna, dev).map_err(|_| {
            ErroGpu::novo(
                TipoErro::Interno,
                "resultado com nulos (divisão inteira por zero?) não vira array",
            )
        })?;
        a.forma = self.forma.clone();
        Ok(a)
    }

    fn cast(e: Expr, para: DType) -> Expr {
        if e.dtype == para {
            e
        } else {
            Expr {
                dtype: para,
                no: No::Cast(Box::new(e), Overflow::Wrap),
            }
        }
    }

    /// Operação elemento a elemento com outro array de mesma forma.
    pub fn binaria(&self, dev: &Device, op: Op, outro: &Array) -> Resultado<Array> {
        if self.forma != outro.forma {
            return Err(invalido(format!(
                "formas diferentes: {:?} e {:?}",
                self.forma, outro.forma
            )));
        }
        let t = promover(self.dtype, outro.dtype);
        let saida = match op {
            Op::DivReal => {
                if t == DType::F32 {
                    DType::F32
                } else {
                    DType::F64
                }
            }
            Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge => {
                return Err(invalido(
                    "comparações de arrays devolvem máscara; use colunas",
                ));
            }
            _ => t,
        };
        let a = Self::cast(Expr::coluna("a", self.dtype), t);
        let b = Self::cast(Expr::coluna("b", outro.dtype), t);
        let e = Expr {
            dtype: saida,
            no: No::Binaria(op, Box::new(a), Box::new(b)),
        };
        let tabela = self.tabela(Some(outro), dev)?;
        let c = avaliar(dev, &tabela, &[&e])?.remove(0);
        self.de_resultado(c, dev)
    }

    /// Operação elemento a elemento com um escalar.
    pub fn escalar(&self, dev: &Device, op: Op, valor: f64) -> Resultado<Array> {
        let lit_t = if valor.fract() == 0.0 && !self.dtype.is_float() && valor.abs() < 9.0e15 {
            self.dtype
        } else {
            promover(self.dtype, DType::F64)
        };
        let saida = match op {
            Op::DivReal => {
                if lit_t == DType::F32 {
                    DType::F32
                } else {
                    DType::F64
                }
            }
            _ => lit_t,
        };
        let lit = if lit_t.is_float() {
            Lit::F(valor)
        } else if lit_t.is_signed() {
            Lit::I(valor as i64)
        } else {
            Lit::U(valor as u64)
        };
        let a = Self::cast(Expr::coluna("a", self.dtype), lit_t);
        let b = Expr {
            dtype: lit_t,
            no: No::Literal(Some(lit)),
        };
        let e = Expr {
            dtype: saida,
            no: No::Binaria(op, Box::new(a), Box::new(b)),
        };
        let tabela = self.tabela(None, dev)?;
        let c = avaliar(dev, &tabela, &[&e])?.remove(0);
        self.de_resultado(c, dev)
    }

    /// Função elemento a elemento (`Raiz`, `Exp`, `Log`, `Sen`, `Cos`, `Neg`,
    /// `Abs`). As matemáticas devolvem float.
    pub fn unaria(&self, dev: &Device, op: Unaria) -> Resultado<Array> {
        let float = matches!(
            op,
            Unaria::Raiz | Unaria::Exp | Unaria::Log | Unaria::Sen | Unaria::Cos
        );
        let t = if float && !self.dtype.is_float() {
            DType::F64
        } else {
            self.dtype
        };
        let a = Self::cast(Expr::coluna("a", self.dtype), t);
        let e = Expr {
            dtype: t,
            no: No::Unaria(op, Box::new(a)),
        };
        let tabela = self.tabela(None, dev)?;
        let c = avaliar(dev, &tabela, &[&e])?.remove(0);
        self.de_resultado(c, dev)
    }

    pub fn somar(&self, dev: &Device, b: &Array) -> Resultado<Array> {
        self.binaria(dev, Op::Soma, b)
    }
    pub fn subtrair(&self, dev: &Device, b: &Array) -> Resultado<Array> {
        self.binaria(dev, Op::Sub, b)
    }
    pub fn multiplicar(&self, dev: &Device, b: &Array) -> Resultado<Array> {
        self.binaria(dev, Op::Mul, b)
    }
    pub fn dividir(&self, dev: &Device, b: &Array) -> Resultado<Array> {
        self.binaria(dev, Op::DivReal, b)
    }

    fn estat(&self, dev: &Device) -> Resultado<crate::ops::reducao::Estatisticas> {
        estatisticas(dev, &self.como_coluna(dev)?)
    }

    /// Soma de todos os elementos.
    pub fn soma(&self, dev: &Device) -> Resultado<f64> {
        Ok(self.estat(dev)?.soma().como_f64())
    }

    /// Média; `None` se vazio.
    pub fn media(&self, dev: &Device) -> Resultado<Option<f64>> {
        Ok(self.estat(dev)?.media())
    }

    /// Mínimo; `None` se vazio.
    pub fn minimo(&self, dev: &Device) -> Resultado<Option<f64>> {
        Ok(self.estat(dev)?.minimo(false, false).map(Valor::como_f64))
    }

    /// Máximo; `None` se vazio.
    pub fn maximo(&self, dev: &Device) -> Resultado<Option<f64>> {
        Ok(self.estat(dev)?.maximo(false, false).map(Valor::como_f64))
    }

    /// Produto escalar de dois vetores.
    pub fn produto_escalar(&self, dev: &Device, b: &Array) -> Resultado<f64> {
        if self.forma.len() != 1 || b.forma.len() != 1 {
            return Err(invalido("produto escalar é entre vetores"));
        }
        self.multiplicar(dev, b)?.soma(dev)
    }

    fn matriz(&self) -> Resultado<(usize, usize)> {
        match self.forma[..] {
            [l, c] => Ok((l, c)),
            _ => Err(invalido("operação de matriz sobre array que não é 2-D")),
        }
    }

    /// Transposta de uma matriz.
    pub fn transpor(&self, dev: &Device) -> Resultado<Array> {
        let (l, c) = self.matriz()?;
        let saida = dev.alocar(l * c * self.dtype.tamanho())?;
        if l * c > 0 {
            let mut defines = defines_base(dev);
            defines.push(("T", self.dtype.nome_cl()));
            let mut k = dev.kernel(&format!("{COMUM}{MATRIZ}"), "transpor", &defines)?;
            k.arg(0, l as u32)?
                .arg(1, c as u32)?
                .arg_buffer(2, &self.dados)?
                .arg_buffer(3, &saida)?;
            dev.lancar(&k, l * c, 0)?;
        }
        Ok(Array {
            dtype: self.dtype,
            forma: vec![c, l],
            dados: Arc::new(saida),
        })
    }

    /// Produto de matrizes `self (m×k) · b (k×n)`, com promoção de tipo.
    pub fn matmul(&self, dev: &Device, b: &Array) -> Resultado<Array> {
        let (m, k) = self.matriz()?;
        let (k2, n) = b.matriz()?;
        if k != k2 {
            return Err(invalido(format!("matmul de {m}×{k} por {k2}×{n}")));
        }
        let t = promover(self.dtype, b.dtype);
        exigir_fp64(dev, &[t])?;
        let a = self.converter(dev, t)?;
        let b = b.converter(dev, t)?;
        let saida = dev.alocar(m * n * t.tamanho())?;
        if m * n > 0 {
            let mut defines = defines_base(dev);
            defines.push(("T", t.nome_cl()));
            let (acc, _) = if t.is_float() {
                (
                    if t == DType::F32 && !dev.info().fp64 {
                        "float"
                    } else {
                        "double"
                    },
                    "",
                )
            } else if t.is_signed() {
                ("long", "")
            } else {
                ("ulong", "")
            };
            defines.push(("ACC", acc));
            let mut kernel = dev.kernel(&format!("{COMUM}{MATRIZ}"), "matmul", &defines)?;
            let tile = 16usize.min(dev.tamanho_grupo(&kernel, 256)?.isqrt().max(1));
            let tile = 1usize << (usize::BITS - 1 - tile.leading_zeros());
            let tile_s = tile.to_string();
            defines.push(("TILE", tile_s.as_str()));
            kernel = dev.kernel(&format!("{COMUM}{MATRIZ}"), "matmul", &defines)?;
            kernel
                .arg(0, m as u32)?
                .arg(1, n as u32)?
                .arg(2, k as u32)?
                .arg_buffer(3, &a.dados)?
                .arg_buffer(4, &b.dados)?
                .arg_buffer(5, &saida)?;
            // 2-D via 1-D: cada work-group cobre um tile TILE×TILE.
            let grupos_l = m.div_ceil(tile);
            let grupos_c = n.div_ceil(tile);
            kernel.arg(6, grupos_c as u32)?;
            dev.lancar(&kernel, grupos_l * grupos_c * tile * tile, tile * tile)?;
        }
        Ok(Array {
            dtype: t,
            forma: vec![m, n],
            dados: Arc::new(saida),
        })
    }

    /// Cópia convertida para `t` (sem cópia se já for).
    pub fn converter(&self, dev: &Device, t: DType) -> Resultado<Array> {
        if self.dtype == t {
            return Ok(self.clone());
        }
        let e = Self::cast(Expr::coluna("a", self.dtype), t);
        let tabela = self.tabela(None, dev)?;
        let c = avaliar(dev, &tabela, &[&e])?.remove(0);
        self.de_resultado(c, dev)
    }
}

const MATRIZ: &str = r#"
__kernel void transpor(uint l, uint c, __global const T* x, __global T* y)
{
    const uint i = get_global_id(0);
    if (i >= l * c) return;
    const uint r = i / c, s = i % c;
    y[s * l + r] = x[i];
}

#ifdef TILE
/* C = A·B, A m×k, B k×n, linha a linha. Cada work-group calcula um bloco
   TILE×TILE de C, trazendo blocos de A e B para a memória local. */
__kernel void matmul(uint m, uint n, uint k, __global const T* a,
                     __global const T* b, __global T* c, uint grupos_c)
{
    __local T ta[TILE][TILE];
    __local T tb[TILE][TILE];
    const uint g = get_group_id(0);
    const uint lid = get_local_id(0);
    const uint ly = lid / TILE, lx = lid % TILE;
    const uint linha = (g / grupos_c) * TILE + ly;
    const uint coluna = (g % grupos_c) * TILE + lx;
    ACC acc = 0;
    for (uint t0 = 0; t0 < k; t0 += TILE) {
        ta[ly][lx] = (linha < m && t0 + lx < k) ? a[linha * k + t0 + lx] : (T)0;
        tb[ly][lx] = (coluna < n && t0 + ly < k) ? b[(t0 + ly) * n + coluna] : (T)0;
        barrier(CLK_LOCAL_MEM_FENCE);
        for (uint j = 0; j < TILE; ++j) acc += (ACC)ta[ly][j] * (ACC)tb[j][lx];
        barrier(CLK_LOCAL_MEM_FENCE);
    }
    if (linha < m && coluna < n) c[linha * n + coluna] = (T)acc;
}
#else
__kernel void matmul(uint m, uint n, uint k, __global const T* a,
                     __global const T* b, __global T* c, uint grupos_c) {}
#endif
"#;
