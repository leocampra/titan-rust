//! Expressões elemento a elemento compiladas para um kernel OpenCL (Fatia 2).
//!
//! O papel do jitify + `transform` do libcudf: cada `select`/`with_columns`/
//! `filter` vira **um** kernel, gerado a partir da árvore de expressões, que
//! lê cada coluna de entrada uma vez e grava todas as saídas (fusão). Cada
//! work-item cuida de 8 linhas, para montar o byte da máscara de validade
//! sem corrida entre work-items.
//!
//! Semântica do Polars:
//! - qualquer operando nulo torna o resultado nulo, salvo `==`/`!=` "validity"
//!   (`eq_missing`), `is_null`/`is_not_null` e a lógica de Kleene de `&`/`|`
//!   sobre booleanos;
//! - inteiros fazem wrap em `+ - *`; divisão inteira e resto por zero são
//!   nulos; `/` (da API Rust), `//` e `%` arredondam para baixo (sinal do
//!   divisor);
//! - comparações de float usam ordem total: NaN é igual a NaN e maior que tudo;
//! - `cast` estrito com overflow é erro: o kernel sinaliza e a consulta volta
//!   para a CPU, que produz o erro do Polars; não estrito vira nulo.

use std::collections::HashMap;
use std::fmt::Write as _;

use polars::prelude::PlSmallStr;

use crate::column::{Column, DType, Table, bytes_mascara};
use crate::device::{Device, ErroGpu, Resultado, TipoErro};
use crate::ops::{COMUM, defines_base, exigir_fp64};

/// Operadores binários.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    Soma,
    Sub,
    Mul,
    /// `RustDivide` (o `/` da API Rust): o `Div` da `Series`, que em
    /// inteiros arredonda para baixo (como `//`) e em float é a divisão comum.
    Div,
    /// `TrueDivide`: sempre float.
    DivReal,
    /// `FloorDivide`.
    DivPiso,
    /// `%` com o sinal do divisor.
    Resto,
    Eq,
    /// `eq_missing`: nulo == nulo.
    EqNulo,
    Ne,
    NeNulo,
    Lt,
    Le,
    Gt,
    Ge,
    /// `&`: Kleene em booleanos, bit a bit em inteiros.
    E,
    /// `|`: Kleene em booleanos, bit a bit em inteiros.
    Ou,
    Xou,
}

/// Operadores unários.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unaria {
    Not,
    IsNull,
    IsNotNull,
    IsNan,
    IsNotNan,
    IsFinite,
    IsInfinite,
    Abs,
    Neg,
    /// Funções matemáticas de float (usadas pelo `ndarray`).
    Raiz,
    Exp,
    Log,
    Sen,
    Cos,
}

/// Como um `cast` trata valores que não cabem no destino.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Overflow {
    /// Erro (a consulta volta para a CPU).
    Estrito,
    /// Vira nulo.
    Nulo,
    /// Faz wrap.
    Wrap,
}

/// Valor literal.
#[derive(Clone, Debug, PartialEq)]
pub enum Lit {
    I(i64),
    U(u64),
    F(f64),
    B(bool),
    /// Texto (só em comparações com colunas de texto).
    S(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum No {
    Coluna(PlSmallStr),
    /// `None` é o literal nulo.
    Literal(Option<Lit>),
    Binaria(Op, Box<Expr>, Box<Expr>),
    Unaria(Unaria, Box<Expr>),
    Cast(Box<Expr>, Overflow),
    /// `when(cond).then(sim).otherwise(nao)`.
    Ternaria(Box<Expr>, Box<Expr>, Box<Expr>),
}

/// Nó da árvore com o dtype de saída que o Polars atribuiu a ele.
#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub dtype: DType,
    pub no: No,
}

impl Expr {
    pub fn coluna(nome: impl Into<PlSmallStr>, dtype: DType) -> Expr {
        Expr {
            dtype,
            no: No::Coluna(nome.into()),
        }
    }

    /// Nome da coluna, se a expressão é só uma referência.
    pub fn como_coluna(&self) -> Option<&PlSmallStr> {
        match &self.no {
            No::Coluna(n) => Some(n),
            _ => None,
        }
    }

    /// Se a expressão lê alguma coluna (sem colunas, seria um escalar).
    pub fn le_coluna(&self) -> bool {
        match &self.no {
            No::Coluna(_) => true,
            No::Literal(_) => false,
            No::Binaria(_, a, b) => a.le_coluna() || b.le_coluna(),
            No::Unaria(_, a) | No::Cast(a, _) => a.le_coluna(),
            No::Ternaria(a, b, c) => a.le_coluna() || b.le_coluna() || c.le_coluna(),
        }
    }

    fn dtypes(&self, saida: &mut Vec<DType>) {
        saida.push(self.dtype);
        match &self.no {
            No::Coluna(_) | No::Literal(_) => {}
            No::Binaria(_, a, b) => {
                a.dtypes(saida);
                b.dtypes(saida);
            }
            No::Unaria(_, a) | No::Cast(a, _) => a.dtypes(saida),
            No::Ternaria(a, b, c) => {
                a.dtypes(saida);
                b.dtypes(saida);
                c.dtypes(saida);
            }
        }
    }
}

/// Tipo sem sinal do mesmo tamanho, para aritmética com wrap definido.
fn sem_sinal(d: DType) -> &'static str {
    match d.tamanho() {
        1 => "uchar",
        2 => "ushort",
        4 => "uint",
        _ => "ulong",
    }
}

/// Literal exato em OpenCL C (inteiros e floats pelos bits).
fn literal_cl(lit: &Lit, d: DType) -> String {
    let t = d.nome_cl();
    match (lit.clone(), d) {
        (Lit::S(_), _) => format!("(({t})0)"),
        (Lit::F(v), DType::F64) => format!("as_double(0x{:016x}UL)", v.to_bits()),
        (Lit::F(v), DType::F32) => format!("as_float(0x{:08x}U)", (v as f32).to_bits()),
        (Lit::I(v), DType::F64) => format!("as_double(0x{:016x}UL)", (v as f64).to_bits()),
        (Lit::U(v), DType::F64) => format!("as_double(0x{:016x}UL)", (v as f64).to_bits()),
        (Lit::I(v), DType::F32) => format!("as_float(0x{:08x}U)", (v as f32).to_bits()),
        (Lit::U(v), DType::F32) => format!("as_float(0x{:08x}U)", (v as f32).to_bits()),
        (Lit::B(b), _) => format!("(({t}){})", u8::from(b)),
        (Lit::I(v), _) => format!("(({t})as_long(0x{:016x}UL))", v as u64),
        (Lit::U(v), _) => format!("(({t})0x{v:016x}UL)"),
        (Lit::F(v), _) => format!("(({t})as_double(0x{:016x}UL))", v.to_bits()),
    }
}

/// Faixa representável de um tipo inteiro, como `(mínimo, máximo)` em i128.
fn faixa(d: DType) -> (i128, i128) {
    match d {
        DType::Bool | DType::Str => (0, 1),
        DType::I8 => (i8::MIN as i128, i8::MAX as i128),
        DType::I16 => (i16::MIN as i128, i16::MAX as i128),
        DType::I32 => (i32::MIN as i128, i32::MAX as i128),
        DType::I64 => (i64::MIN as i128, i64::MAX as i128),
        DType::U8 => (0, u8::MAX as i128),
        DType::U16 => (0, u16::MAX as i128),
        DType::U32 => (0, u32::MAX as i128),
        DType::U64 => (0, u64::MAX as i128),
        DType::F32 | DType::F64 => (i128::MIN, i128::MAX),
    }
}

/// Condição (em OpenCL C) de que o inteiro `x` do tipo `de` cabe em `para`.
fn cabe_inteiro(x: &str, de: DType, para: DType) -> String {
    let (dmin, dmax) = faixa(de);
    let (pmin, pmax) = faixa(para);
    let mut conds = Vec::new();
    if pmin > dmin {
        // Só tipos com sinal chegam aqui com mínimo menor que o destino.
        conds.push(format!("((long){x} >= (long)({pmin}L))"));
    }
    if pmax < dmax {
        if de.is_signed() {
            conds.push(format!("((long){x} <= (long)({pmax}L))"));
        } else {
            conds.push(format!("((ulong){x} <= (ulong)({pmax}UL))"));
        }
    }
    if conds.is_empty() {
        "1".to_string()
    } else {
        conds.join(" && ")
    }
}

/// Condição de que o float `x` cabe no inteiro `para` depois de truncado
/// (NaN não cabe). O limite superior `2^k` é exato em `float` e `double`; o
/// inferior exclusivo `mínimo - 1` só é usado quando também é exato no tipo
/// de origem, senão vale `>= mínimo` (a diferença está abaixo da precisão).
fn cabe_float(x: &str, de: DType, para: DType) -> String {
    let (pmin, pmax) = faixa(para);
    let lit = |v: f64| {
        if de == DType::F64 {
            format!("as_double(0x{:016x}UL)", v.to_bits())
        } else {
            format!("as_float(0x{:08x}U)", (v as f32).to_bits())
        }
    };
    let exato = |v: i128| {
        if de == DType::F64 {
            (v as f64) as i128 == v
        } else {
            (v as f32) as i128 == v
        }
    };
    let sup = format!("{x} < {}", lit((pmax + 1) as f64));
    let inf = if exato(pmin - 1) {
        format!("{x} > {}", lit((pmin - 1) as f64))
    } else {
        format!("{x} >= {}", lit(pmin as f64))
    };
    format!("(!isnan({x}) && {inf} && {sup})")
}

/// Gerador do corpo do kernel.
struct Gerador<'a> {
    tabela: &'a Table,
    /// Colunas de entrada usadas, na ordem dos parâmetros.
    entradas: Vec<PlSmallStr>,
    indices: HashMap<PlSmallStr, usize>,
    corpo: String,
    prox: usize,
    /// Declarações no escopo do programa (literais de texto).
    globais: String,
    /// Variáveis de texto: nome da variável → como acessar os bytes.
    textos: HashMap<String, Texto>,
}

/// Onde estão os bytes de um valor de texto dentro do kernel.
#[derive(Clone)]
struct Texto {
    ponteiro: String,
    inicio: String,
    tamanho: String,
    constante: bool,
}

/// Comparação lexicográfica por bytes (a ordem do Polars para UTF-8), nas
/// quatro combinações de espaço de endereço.
const COMPARA_TEXTO: &str = r#"
#define TITAN_CMP(NOME, EA, EB) \
inline int NOME(EA const uchar* a, uint la, EB const uchar* b, uint lb) \
{ \
    const uint n = la < lb ? la : lb; \
    for (uint i = 0; i < n; ++i) \
        if (a[i] != b[i]) return a[i] < b[i] ? -1 : 1; \
    return la < lb ? -1 : (la > lb ? 1 : 0); \
}
TITAN_CMP(titan_cmp_gg, __global, __global)
TITAN_CMP(titan_cmp_gc, __global, __constant)
TITAN_CMP(titan_cmp_cg, __constant, __global)
TITAN_CMP(titan_cmp_cc, __constant, __constant)
"#;

impl Gerador<'_> {
    /// Valor de texto: coluna ou literal.
    fn gerar_texto(&mut self, e: &Expr) -> Resultado<(Texto, String)> {
        let k = self.var();
        let ok = format!("ok{k}");
        let texto = match &e.no {
            No::Coluna(nome) => {
                let i = self.entrada(nome)?;
                let _ = writeln!(self.corpo, "        const uint s{k} = off{i}[i];");
                let _ = writeln!(
                    self.corpo,
                    "        const uint l{k} = off{i}[i + 1u] - s{k};"
                );
                let _ = writeln!(
                    self.corpo,
                    "        const uint {ok} = tm{i} ? titan_valido(m{i}, i) : 1u;"
                );
                Texto {
                    ponteiro: format!("c{i}"),
                    inicio: format!("s{k}"),
                    tamanho: format!("l{k}"),
                    constante: false,
                }
            }
            No::Literal(lit) => {
                let bytes: Vec<u8> = match lit {
                    Some(Lit::S(t)) => t.as_bytes().to_vec(),
                    None => Vec::new(),
                    Some(_) => {
                        return Err(ErroGpu::nao_suportado(
                            "literal não textual comparado com texto",
                        ));
                    }
                };
                let lista = if bytes.is_empty() {
                    "0".to_string()
                } else {
                    bytes
                        .iter()
                        .map(|b| b.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                };
                let _ = writeln!(self.globais, "__constant uchar lit{k}[] = {{{lista}}};");
                let valido = if lit.is_some() { "1u" } else { "0u" };
                let _ = writeln!(self.corpo, "        const uint {ok} = {valido};");
                Texto {
                    ponteiro: format!("lit{k}"),
                    inicio: "0u".to_string(),
                    tamanho: format!("{}u", bytes.len()),
                    constante: true,
                }
            }
            _ => return Err(ErroGpu::nao_suportado("expressão que produz texto")),
        };
        self.textos.insert(format!("v{k}"), texto.clone());
        Ok((texto, ok))
    }

    /// Comparação entre dois textos, gravada em `v` (bool) e `ok`.
    fn comparar_texto(&mut self, op: Op, a: &Expr, b: &Expr, v: &str, ok: &str) -> Resultado<()> {
        if a.dtype != DType::Str || b.dtype != DType::Str {
            return Err(ErroGpu::nao_suportado("comparação de texto com não texto"));
        }
        let (ta, aok) = self.gerar_texto(a)?;
        let (tb, bok) = self.gerar_texto(b)?;
        let f = match (ta.constante, tb.constante) {
            (false, false) => "titan_cmp_gg",
            (false, true) => "titan_cmp_gc",
            (true, false) => "titan_cmp_cg",
            (true, true) => "titan_cmp_cc",
        };
        let k = self.prox;
        let _ = writeln!(
            self.corpo,
            "        const int cmp{k} = {f}({} + {}, {}, {} + {}, {});",
            ta.ponteiro, ta.inicio, ta.tamanho, tb.ponteiro, tb.inicio, tb.tamanho
        );
        let cond = match op {
            Op::Eq => format!("cmp{k} == 0"),
            Op::Ne => format!("cmp{k} != 0"),
            Op::Lt => format!("cmp{k} < 0"),
            Op::Le => format!("cmp{k} <= 0"),
            Op::Gt => format!("cmp{k} > 0"),
            Op::Ge => format!("cmp{k} >= 0"),
            Op::EqNulo => format!("(({aok} && {bok}) ? cmp{k} == 0 : ({aok} == {bok}))"),
            Op::NeNulo => format!("(({aok} && {bok}) ? cmp{k} != 0 : ({aok} != {bok}))"),
            _ => return Err(ErroGpu::nao_suportado("operação aritmética sobre texto")),
        };
        let valido = if matches!(op, Op::EqNulo | Op::NeNulo) {
            "1u".to_string()
        } else {
            format!("({aok} && {bok})")
        };
        let _ = writeln!(
            self.corpo,
            "        const uchar {v} = (uchar)(({cond}) != 0);"
        );
        let _ = writeln!(self.corpo, "        const uint {ok} = {valido};");
        Ok(())
    }

    fn var(&mut self) -> usize {
        self.prox += 1;
        self.prox
    }

    fn entrada(&mut self, nome: &PlSmallStr) -> Resultado<usize> {
        if let Some(&i) = self.indices.get(nome) {
            return Ok(i);
        }
        if self.tabela.coluna(nome).is_none() {
            return Err(ErroGpu::novo(
                TipoErro::Interno,
                format!("coluna '{nome}' ausente da entrada da expressão"),
            ));
        }
        let i = self.entradas.len();
        self.entradas.push(nome.clone());
        self.indices.insert(nome.clone(), i);
        Ok(i)
    }

    /// Emite o código de `e` e devolve (variável do valor, variável de ok).
    fn gerar(&mut self, e: &Expr) -> Resultado<(String, String)> {
        if e.dtype == DType::Str {
            // Texto só existe como operando: devolve a validade e um valor
            // fictício (comparações vão por `comparar_texto`).
            let (_, ok) = self.gerar_texto(e)?;
            return Ok(("0".to_string(), ok));
        }
        let t = e.dtype.nome_cl();
        let k = self.var();
        let (v, ok) = (format!("v{k}"), format!("ok{k}"));
        match &e.no {
            No::Coluna(nome) => {
                let i = self.entrada(nome)?;
                let _ = writeln!(self.corpo, "        const {t} {v} = c{i}[i];");
                let _ = writeln!(
                    self.corpo,
                    "        const uint {ok} = tm{i} ? titan_valido(m{i}, i) : 1u;"
                );
            }
            No::Literal(None) => {
                let _ = writeln!(self.corpo, "        const {t} {v} = ({t})0;");
                let _ = writeln!(self.corpo, "        const uint {ok} = 0u;");
            }
            No::Literal(Some(lit)) => {
                let _ = writeln!(
                    self.corpo,
                    "        const {t} {v} = {};",
                    literal_cl(lit, e.dtype)
                );
                let _ = writeln!(self.corpo, "        const uint {ok} = 1u;");
            }
            No::Cast(a, modo) => {
                let (av, aok) = self.gerar(a)?;
                let de = a.dtype;
                let para = e.dtype;
                let cabe = if para == DType::Bool || para.is_float() {
                    "1".to_string()
                } else if de.is_float() {
                    cabe_float(&av, de, para)
                } else {
                    cabe_inteiro(&av, de, para)
                };
                let valor = if para == DType::Bool {
                    format!("({t})({av} != 0)")
                } else if *modo == Overflow::Wrap && !de.is_float() && !para.is_float() {
                    // Conversão para o sem sinal é definida (módulo 2^n).
                    format!("({t})({})({av})", sem_sinal(para))
                } else {
                    format!("({t})({av})")
                };
                let _ = writeln!(self.corpo, "        const uint cabe{k} = {cabe};");
                let _ = writeln!(
                    self.corpo,
                    "        const {t} {v} = cabe{k} ? {valor} : ({t})0;"
                );
                match modo {
                    Overflow::Estrito => {
                        let _ = writeln!(self.corpo, "        if ({aok} && !cabe{k}) *erro = 1u;");
                        let _ = writeln!(self.corpo, "        const uint {ok} = {aok};");
                    }
                    Overflow::Nulo => {
                        let _ = writeln!(self.corpo, "        const uint {ok} = {aok} && cabe{k};");
                    }
                    Overflow::Wrap => {
                        if de.is_float() && !para.is_float() && para != DType::Bool {
                            let _ =
                                writeln!(self.corpo, "        const uint {ok} = {aok} && cabe{k};");
                        } else {
                            let _ = writeln!(self.corpo, "        const uint {ok} = {aok};");
                        }
                    }
                }
            }
            No::Unaria(op, a) => {
                let (av, aok) = self.gerar(a)?;
                let (valor, valido) = match op {
                    Unaria::IsNull => (format!("({t})(!{aok})"), "1u".to_string()),
                    Unaria::IsNotNull => (format!("({t})({aok} != 0)"), "1u".to_string()),
                    Unaria::Not if a.dtype == DType::Bool => (format!("({t})(!{av})"), aok),
                    Unaria::Not => (format!("({t})(~{av})"), aok),
                    Unaria::IsNan => (format!("({t})(isnan({av}) != 0)"), aok),
                    Unaria::IsNotNan => (format!("({t})(!isnan({av}))"), aok),
                    Unaria::IsFinite => (format!("({t})(isfinite({av}) != 0)"), aok),
                    Unaria::IsInfinite => (format!("({t})(isinf({av}) != 0)"), aok),
                    Unaria::Abs if e.dtype.is_float() => (format!("fabs({av})"), aok),
                    Unaria::Abs if e.dtype.is_signed() => {
                        let u = sem_sinal(e.dtype);
                        (
                            format!("({av} < 0 ? ({t})(({u})0 - ({u}){av}) : {av})"),
                            aok,
                        )
                    }
                    Unaria::Abs => (av.clone(), aok),
                    Unaria::Neg if e.dtype.is_float() => (format!("(-{av})"), aok),
                    Unaria::Neg => {
                        let u = sem_sinal(e.dtype);
                        (format!("({t})(({u})0 - ({u}){av})"), aok)
                    }
                    Unaria::Raiz => (format!("sqrt(({t}){av})"), aok),
                    Unaria::Exp => (format!("exp(({t}){av})"), aok),
                    Unaria::Log => (format!("log(({t}){av})"), aok),
                    Unaria::Sen => (format!("sin(({t}){av})"), aok),
                    Unaria::Cos => (format!("cos(({t}){av})"), aok),
                };
                let _ = writeln!(self.corpo, "        const {t} {v} = {valor};");
                let _ = writeln!(self.corpo, "        const uint {ok} = {valido};");
            }
            No::Ternaria(c, s, n) => {
                let (cv, cok) = self.gerar(c)?;
                let (sv, sok) = self.gerar(s)?;
                let (nv, nok) = self.gerar(n)?;
                let _ = writeln!(self.corpo, "        const uint esc{k} = {cok} && {cv};");
                let _ = writeln!(
                    self.corpo,
                    "        const {t} {v} = esc{k} ? ({t}){sv} : ({t}){nv};"
                );
                let _ = writeln!(
                    self.corpo,
                    "        const uint {ok} = esc{k} ? {sok} : {nok};"
                );
            }
            No::Binaria(op, a, b) => self.binaria(k, *op, e.dtype, a, b, &v, &ok)?,
        }
        Ok((v, ok))
    }

    #[allow(clippy::too_many_arguments)]
    fn binaria(
        &mut self,
        k: usize,
        op: Op,
        saida: DType,
        a: &Expr,
        b: &Expr,
        v: &str,
        ok: &str,
    ) -> Resultado<()> {
        if a.dtype == DType::Str || b.dtype == DType::Str {
            return self.comparar_texto(op, a, b, v, ok);
        }
        let (av, aok) = self.gerar(a)?;
        let (bv, bok) = self.gerar(b)?;
        let t = saida.nome_cl();
        let ambos = format!("({aok} && {bok})");
        let mut linha = |s: String| {
            let _ = writeln!(self.corpo, "        {s}");
        };
        match op {
            Op::Soma | Op::Sub | Op::Mul => {
                let sinal = match op {
                    Op::Soma => "+",
                    Op::Sub => "-",
                    _ => "*",
                };
                if saida.is_float() {
                    linha(format!("const {t} {v} = ({t}){av} {sinal} ({t}){bv};"));
                } else {
                    let u = sem_sinal(saida);
                    linha(format!(
                        "const {t} {v} = ({t})(({u})({t}){av} {sinal} ({u})({t}){bv});"
                    ));
                }
                linha(format!("const uint {ok} = {ambos};"));
            }
            Op::DivReal => {
                linha(format!("const {t} {v} = ({t}){av} / ({t}){bv};"));
                linha(format!("const uint {ok} = {ambos};"));
            }
            Op::Div | Op::DivPiso | Op::Resto if saida.is_float() => {
                let expr = match op {
                    Op::Div => format!("({t}){av} / ({t}){bv}"),
                    Op::DivPiso => format!("floor(({t}){av} / ({t}){bv})"),
                    _ => format!("({t}){av} - ({t}){bv} * floor(({t}){av} / ({t}){bv})"),
                };
                linha(format!("const {t} {v} = {expr};"));
                linha(format!("const uint {ok} = {ambos};"));
            }
            Op::Div | Op::DivPiso | Op::Resto => {
                let u = sem_sinal(saida);
                linha(format!("const {t} x{k} = ({t}){av};"));
                linha(format!("const {t} y{k} = ({t}){bv};"));
                linha(format!("const uint nz{k} = y{k} != ({t})0;"));
                let neg1 = if saida.is_signed() {
                    format!("y{k} == ({t})-1")
                } else {
                    "0".to_string()
                };
                // Divisor -1 é tratado à parte: MIN / -1 transborda.
                linha(format!("const uint m1{k} = {neg1};"));
                linha(format!(
                    "const {t} ys{k} = (nz{k} && !m1{k}) ? y{k} : ({t})1;"
                ));
                match op {
                    Op::Div | Op::DivPiso => {
                        linha(format!("{t} q{k} = x{k} / ys{k};"));
                        if saida.is_signed() {
                            linha(format!(
                                "if ((x{k} % ys{k} != 0) && ((x{k} < 0) != (ys{k} < 0))) q{k} -= 1;"
                            ));
                        }
                        linha(format!(
                            "const {t} {v} = m1{k} ? ({t})(({u})0 - ({u})x{k}) : q{k};"
                        ));
                    }
                    _ => {
                        linha(format!("{t} r{k} = x{k} % ys{k};"));
                        if saida.is_signed() {
                            linha(format!(
                                "if (r{k} != 0 && ((r{k} < 0) != (ys{k} < 0))) r{k} += ys{k};"
                            ));
                        }
                        linha(format!("const {t} {v} = m1{k} ? ({t})0 : r{k};"));
                    }
                }
                linha(format!("const uint {ok} = {ambos} && nz{k};"));
            }
            Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge | Op::EqNulo | Op::NeNulo => {
                let ct = tipo_comparacao(a.dtype, b.dtype)?;
                let c = ct.nome_cl();
                linha(format!("const {c} x{k} = ({c}){av};"));
                linha(format!("const {c} y{k} = ({c}){bv};"));
                let (eq, lt) = if ct.is_float() {
                    (
                        format!("((x{k} == y{k}) || (isnan(x{k}) && isnan(y{k})))"),
                        format!("(isnan(y{k}) ? !isnan(x{k}) : (x{k} < y{k}))"),
                    )
                } else {
                    (format!("(x{k} == y{k})"), format!("(x{k} < y{k})"))
                };
                let gt = if ct.is_float() {
                    format!("(isnan(x{k}) ? !isnan(y{k}) : (x{k} > y{k}))")
                } else {
                    format!("(x{k} > y{k})")
                };
                let cond = match op {
                    Op::Eq => eq.clone(),
                    Op::Ne => format!("!{eq}"),
                    Op::Lt => lt,
                    Op::Le => format!("!{gt}"),
                    Op::Gt => gt,
                    Op::Ge => format!("!{lt}"),
                    Op::EqNulo => format!("(({aok} && {bok}) ? {eq} : ({aok} == {bok}))"),
                    _ => format!("(({aok} && {bok}) ? !{eq} : ({aok} != {bok}))"),
                };
                linha(format!("const {t} {v} = ({t})({cond} != 0);"));
                let valido = if matches!(op, Op::EqNulo | Op::NeNulo) {
                    "1u".to_string()
                } else {
                    ambos
                };
                linha(format!("const uint {ok} = {valido};"));
            }
            Op::E | Op::Ou if saida == DType::Bool => {
                // Lógica de Kleene: false & nulo = false; true | nulo = true.
                let (dom, vdom) = if op == Op::E { ("!", "0") } else { ("", "1") };
                linha(format!(
                    "const uint dom{k} = ({aok} && {dom}{av}) || ({bok} && {dom}{bv});"
                ));
                let neutro = if op == Op::E {
                    format!("({av} && {bv})")
                } else {
                    format!("({av} || {bv})")
                };
                linha(format!(
                    "const {t} {v} = dom{k} ? ({t}){vdom} : ({t})({neutro} != 0);"
                ));
                linha(format!("const uint {ok} = dom{k} || {ambos};"));
            }
            Op::E | Op::Ou | Op::Xou => {
                let s = match op {
                    Op::E => "&",
                    Op::Ou => "|",
                    _ => "^",
                };
                linha(format!("const {t} {v} = ({t})(({t}){av} {s} ({t}){bv});"));
                linha(format!("const uint {ok} = {ambos};"));
            }
        }
        Ok(())
    }
}

/// Tipo em que dois operandos são comparados. O Polars já insere `cast` para
/// o supertipo; tipos diferentes aqui são só combinações seguras.
fn tipo_comparacao(a: DType, b: DType) -> Resultado<DType> {
    if a == b {
        return Ok(a);
    }
    if a.is_float() || b.is_float() {
        return Ok(if a == DType::F64 || b == DType::F64 {
            DType::F64
        } else {
            DType::F32
        });
    }
    if a.is_signed() == b.is_signed() {
        return Ok(if a.tamanho() >= b.tamanho() { a } else { b });
    }
    Err(ErroGpu::nao_suportado(format!(
        "comparação entre {a:?} e {b:?} sem cast explícito"
    )))
}

const MOLDE: &str = r#"
__kernel void avalia(uint n, __global uint* erro PARAMS)
{
    const uint base = get_global_id(0) * 8u;
    if (base >= n) return;
    const uint fim = min(n - base, 8u);
DECLARA
    for (uint r = 0; r < fim; ++r) {
        const uint i = base + r;
CORPO
    }
FECHA
}
"#;

/// Avalia `exprs` sobre as linhas de `tabela`, devolvendo uma coluna por
/// expressão. Referências simples a colunas não geram kernel.
pub fn avaliar(dev: &Device, tabela: &Table, exprs: &[&Expr]) -> Resultado<Vec<Column>> {
    let n = tabela.altura();
    if n > (u32::MAX >> 1) as usize {
        return Err(ErroGpu::nao_suportado("tabela com mais de 2^31-1 linhas"));
    }
    let mut dtypes = Vec::new();
    for e in exprs {
        e.dtypes(&mut dtypes);
    }
    exigir_fp64(dev, &dtypes)?;

    let mut ger = Gerador {
        tabela,
        entradas: Vec::new(),
        indices: HashMap::new(),
        corpo: String::new(),
        prox: 0,
        globais: String::new(),
        textos: HashMap::new(),
    };
    // (índice da saída em `exprs`, variável do valor, variável de ok)
    let mut calculadas = Vec::new();
    for (j, e) in exprs.iter().enumerate() {
        if e.como_coluna().is_some() {
            continue;
        }
        if e.dtype == DType::Str {
            return Err(ErroGpu::nao_suportado("expressão que produz texto"));
        }
        let (v, ok) = ger.gerar(e)?;
        calculadas.push((j, v, ok));
    }

    let mut resultado: Vec<Option<Column>> = exprs
        .iter()
        .map(|e| {
            e.como_coluna()
                .and_then(|nome| tabela.coluna(nome).cloned())
        })
        .collect();
    for (j, e) in exprs.iter().enumerate() {
        if let Some(nome) = e.como_coluna()
            && resultado[j].is_none()
        {
            return Err(ErroGpu::novo(
                TipoErro::Interno,
                format!("coluna '{nome}' ausente da entrada da expressão"),
            ));
        }
    }
    if calculadas.is_empty() {
        return Ok(resultado.into_iter().map(Option::unwrap).collect());
    }

    let mut params = String::new();
    for (i, nome) in ger.entradas.iter().enumerate() {
        let d = tabela.coluna(nome).unwrap().dtype();
        let t = d.nome_cl();
        let _ = write!(params, ", __global const {t}* c{i}");
        if d == DType::Str {
            let _ = write!(params, ", __global const uint* off{i}");
        }
        let _ = write!(params, ", __global const uchar* m{i}, uint tm{i}");
    }
    let mut declara = String::new();
    let mut corpo = ger.corpo.clone();
    let mut fecha = String::new();
    for (s, (j, v, ok)) in calculadas.iter().enumerate() {
        let t = exprs[*j].dtype.nome_cl();
        let _ = write!(
            params,
            ", __global {t}* o{s}, __global uchar* om{s}, __global uint* nn{s}"
        );
        let _ = writeln!(declara, "    uchar mascara{s} = 0;");
        let _ = writeln!(corpo, "        o{s}[i] = {v};");
        let _ = writeln!(
            corpo,
            "        mascara{s} |= (uchar)(({ok} ? 1u : 0u) << r);"
        );
        let _ = writeln!(fecha, "    om{s}[base >> 3] = mascara{s};");
        let _ = writeln!(
            fecha,
            "    if (fim - popcount(mascara{s}) != 0) atomic_add(nn{s}, fim - popcount(mascara{s}));"
        );
    }
    let fonte = format!(
        "{COMUM}{COMPARA_TEXTO}{}{}",
        ger.globais,
        MOLDE
            .replace("PARAMS", &params)
            .replace("DECLARA", &declara)
            .replace("CORPO", &corpo)
            .replace("FECHA", &fecha)
    );
    if std::env::var("TITAN_GPU_DUMP").is_ok_and(|v| v == "1") {
        eprintln!("titan-gpu: kernel gerado:\n{fonte}");
    }
    let defines = defines_base(dev);
    let mut k = dev.kernel(&fonte, "avalia", &defines)?;

    let vazio = dev.alocar(0)?;
    let erro = dev.enviar(&[0u32])?;
    let mut arg = 0u32;
    k.arg(arg, n as u32)?;
    arg += 1;
    k.arg_buffer(arg, &erro)?;
    arg += 1;
    for nome in &ger.entradas {
        let c = tabela.coluna(nome).unwrap();
        k.arg_buffer(arg, c.dados())?;
        arg += 1;
        if c.dtype() == DType::Str {
            let offs = c
                .offsets()
                .ok_or_else(|| ErroGpu::novo(TipoErro::Interno, "coluna de texto sem offsets"))?;
            k.arg_buffer(arg, offs)?;
            arg += 1;
        }
        k.arg_buffer(arg, c.validade().unwrap_or(&vazio))?
            .arg(arg + 1, u32::from(c.validade().is_some()))?;
        arg += 2;
    }
    let mut saidas = Vec::new();
    for (j, _, _) in &calculadas {
        let d = exprs[*j].dtype;
        let dados = dev.alocar(n * d.tamanho())?;
        let mascara = dev.alocar(bytes_mascara(n))?;
        let nulos = dev.enviar(&[0u32])?;
        k.arg_buffer(arg, &dados)?
            .arg_buffer(arg + 1, &mascara)?
            .arg_buffer(arg + 2, &nulos)?;
        arg += 3;
        saidas.push((*j, d, dados, mascara, nulos));
    }
    let itens = n.div_ceil(8);
    let wg = dev.tamanho_grupo(&k, 128)?;
    dev.lancar(&k, itens.div_ceil(wg) * wg, wg)?;

    if dev.ler::<u32>(&erro, 0, 1)?[0] != 0 {
        return Err(ErroGpu::nao_suportado(
            "cast estrito com overflow: a CPU reporta o erro",
        ));
    }
    for (j, d, dados, mascara, nulos) in saidas {
        let nulos = dev.ler::<u32>(&nulos, 0, 1)?[0] as usize;
        resultado[j] = Some(Column::nova(d, n, dados, Some(mascara), nulos));
    }
    Ok(resultado.into_iter().map(Option::unwrap).collect())
}
