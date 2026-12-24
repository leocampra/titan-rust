//! Tradução do IR otimizado do Polars para o plano da GPU (o
//! `dsl/translate.py` do cudf_polars). Cada nó ou expressão que a GPU não
//! sabe executar vira `Err(motivo)`, e um único `Err` manda a consulta
//! inteira para a CPU.

use std::sync::Arc;

use polars::chunked_array::cast::CastOptions;
use polars::prelude::{
    AnyValue, DataFrame, DataType, JoinType, JoinValidation, Operator, PlSmallStr, Schema,
    SchemaRef, UniqueKeepStrategy,
};
use polars_plan::plans::expr_ir::ExprIR;
use polars_plan::plans::options::JoinTypeOptionsIR;
use polars_plan::plans::{AExpr, IR, IRAggExpr, IRBooleanFunction, IRFunctionExpr, ToFieldContext};
use polars_utils::arena::{Arena, Node};

use crate::column::DType;
use crate::expr::{Expr, Lit, No, Op, Overflow, Unaria};
use crate::ops::junta::Manter;

/// Plano que a GPU executa.
#[derive(Debug)]
pub enum Plano {
    /// `DataFrameScan`: dados já em memória, com projeção opcional.
    Scan {
        df: Arc<DataFrame>,
        colunas: Option<Vec<PlSmallStr>>,
    },
    /// `SimpleProjection`: só escolhe colunas.
    Projecao {
        entrada: Box<Plano>,
        colunas: Vec<PlSmallStr>,
    },
    /// `Filter`: mantém as linhas em que o predicado é verdadeiro.
    Filtro {
        entrada: Box<Plano>,
        predicado: Expr,
    },
    /// `Select` elemento a elemento: uma coluna por expressão.
    Selecao {
        entrada: Box<Plano>,
        saidas: Vec<(PlSmallStr, Expr)>,
    },
    /// `HStack` (`with_columns`): acrescenta ou troca colunas.
    Colunas {
        entrada: Box<Plano>,
        novas: Vec<(PlSmallStr, Expr)>,
        ordem: Vec<PlSmallStr>,
    },
    /// `Select` cujas expressões são todas agregações escalares.
    Agregacao {
        entrada: Box<Plano>,
        saidas: Vec<Saida>,
    },
    /// `Slice`.
    Fatia {
        entrada: Box<Plano>,
        offset: i64,
        len: usize,
    },
    /// `Sort`, com `slice` opcional (top-k).
    Ordena {
        entrada: Box<Plano>,
        chaves: Vec<ChaveOrdem>,
        fatia: Option<(i64, usize)>,
    },
    /// `GroupBy` com agregações por grupo.
    Agrupa {
        entrada: Box<Plano>,
        chaves: Vec<(PlSmallStr, Expr)>,
        aggs: Vec<Saida>,
        manter_ordem: bool,
        fatia: Option<(i64, usize)>,
    },
    /// `Join` por igualdade (inner ou left).
    Junta {
        esquerda: Box<Plano>,
        direita: Box<Plano>,
        chaves_esq: Vec<Expr>,
        chaves_dir: Vec<Expr>,
        left_join: bool,
        nulos_iguais: bool,
        /// Colunas da direita que vão para a saída, na ordem.
        colunas_dir: Vec<PlSmallStr>,
        /// Nomes da saída: esquerda inteira, depois `colunas_dir`.
        nomes: Vec<PlSmallStr>,
        fatia: Option<(i64, usize)>,
    },
    /// `Distinct` (`unique`).
    Distinto {
        entrada: Box<Plano>,
        subconjunto: Option<Vec<PlSmallStr>>,
        manter: Manter,
        fatia: Option<(i64, usize)>,
    },
}

/// Chave de ordenação traduzida.
#[derive(Debug)]
pub struct ChaveOrdem {
    pub expr: Expr,
    pub decrescente: bool,
    pub nulos_no_fim: bool,
}

/// Uma coluna de saída de uma agregação.
#[derive(Debug)]
pub struct Saida {
    pub nome: PlSmallStr,
    pub dtype: DataType,
    pub agg: Agg,
}

/// Agregações escalares suportadas, sobre uma expressão elemento a elemento.
#[derive(Debug, Clone, PartialEq)]
pub enum Agg {
    Soma {
        expr: Expr,
        null_on_empty: bool,
    },
    Media {
        expr: Expr,
    },
    Min {
        expr: Expr,
        propagate_nans: bool,
        propagate_nulls: bool,
    },
    Max {
        expr: Expr,
        propagate_nans: bool,
        propagate_nulls: bool,
    },
    Contagem {
        expr: Expr,
        include_nulls: bool,
    },
    /// `first()`: só por grupo.
    Primeiro {
        expr: Expr,
    },
    /// `last()`: só por grupo.
    Ultimo {
        expr: Expr,
    },
    /// `pl.len()`: linhas da entrada (ou do grupo).
    Linhas,
}

impl Agg {
    pub fn expr(&self) -> Option<&Expr> {
        match self {
            Agg::Soma { expr, .. }
            | Agg::Media { expr }
            | Agg::Min { expr, .. }
            | Agg::Max { expr, .. }
            | Agg::Contagem { expr, .. }
            | Agg::Primeiro { expr }
            | Agg::Ultimo { expr } => Some(expr),
            Agg::Linhas => None,
        }
    }
}

type Traducao<T> = Result<T, String>;

/// Traduz o plano a partir de `raiz`, ou diz por que não dá.
pub fn traduzir(raiz: Node, lp: &Arena<IR>, ex: &Arena<AExpr>) -> Traducao<Plano> {
    let plano = no(raiz, lp, ex)?;
    if !plano.computa() {
        // Só mover dados para a GPU e de volta não acelera nada.
        return Err("o plano não tem computação para a GPU".to_string());
    }
    Ok(plano)
}

impl Plano {
    /// Se algum nó do plano faz trabalho além de escolher ou fatiar linhas.
    pub fn computa(&self) -> bool {
        match self {
            Plano::Scan { .. } => false,
            Plano::Projecao { entrada, .. } | Plano::Fatia { entrada, .. } => entrada.computa(),
            Plano::Selecao { entrada, saidas } => {
                saidas.iter().any(|(_, e)| e.como_coluna().is_none()) || entrada.computa()
            }
            Plano::Filtro { .. }
            | Plano::Colunas { .. }
            | Plano::Agregacao { .. }
            | Plano::Ordena { .. }
            | Plano::Agrupa { .. }
            | Plano::Junta { .. }
            | Plano::Distinto { .. } => true,
        }
    }
}

fn schema_de(n: Node, lp: &Arena<IR>) -> SchemaRef {
    lp.get(n).schema(lp).into_owned()
}

fn no(n: Node, lp: &Arena<IR>, ex: &Arena<AExpr>) -> Traducao<Plano> {
    match lp.get(n) {
        IR::DataFrameScan {
            df, output_schema, ..
        } => Ok(Plano::Scan {
            df: df.clone(),
            colunas: output_schema.as_ref().map(nomes),
        }),
        IR::SimpleProjection { input, columns } => Ok(Plano::Projecao {
            entrada: Box::new(no(*input, lp, ex)?),
            colunas: nomes(columns),
        }),
        IR::Filter { input, predicate } => {
            // Poda dinâmica do top-k (`sort().limit()`): só descarta linhas
            // que não entrariam no resultado, que o `Sort` acima recalcula.
            if let AExpr::Function {
                function:
                    IRFunctionExpr::DynamicPred { .. } | IRFunctionExpr::DynamicSkipBatch { .. },
                ..
            } = ex.get(predicate.node())
            {
                return no(*input, lp, ex);
            }
            let schema = schema_de(*input, lp);
            let predicado = expr(predicate.node(), ex, &schema)?;
            if predicado.dtype != DType::Bool {
                return Err("predicado de filtro não booleano".to_string());
            }
            Ok(Plano::Filtro {
                entrada: Box::new(no(*input, lp, ex)?),
                predicado,
            })
        }
        IR::Select {
            input,
            expr: exprs,
            schema,
            ..
        } => {
            let entrada_schema = schema_de(*input, lp);
            let entrada = Box::new(no(*input, lp, ex)?);
            let aggs = exprs.iter().filter(|e| e_agregacao(e.node(), ex)).count();
            if aggs == exprs.len() {
                let saidas = exprs
                    .iter()
                    .map(|e| saida(e, schema, &entrada_schema, ex, false))
                    .collect::<Traducao<Vec<_>>>()?;
                Ok(Plano::Agregacao { entrada, saidas })
            } else if aggs == 0 {
                let saidas = exprs
                    .iter()
                    .map(|e| elementwise(e, &entrada_schema, ex))
                    .collect::<Traducao<Vec<_>>>()?;
                Ok(Plano::Selecao { entrada, saidas })
            } else {
                Err("select misturando agregações e expressões por linha".to_string())
            }
        }
        IR::HStack {
            input,
            exprs,
            schema,
            ..
        } => {
            let entrada_schema = schema_de(*input, lp);
            let novas = exprs
                .iter()
                .map(|e| elementwise(e, &entrada_schema, ex))
                .collect::<Traducao<Vec<_>>>()?;
            Ok(Plano::Colunas {
                entrada: Box::new(no(*input, lp, ex)?),
                novas,
                ordem: nomes(schema),
            })
        }
        IR::Slice { input, offset, len } => Ok(Plano::Fatia {
            entrada: Box::new(no(*input, lp, ex)?),
            offset: *offset,
            len: *len as usize,
        }),
        IR::Sort {
            input,
            by_column,
            slice,
            sort_options,
        } => {
            let entrada_schema = schema_de(*input, lp);
            let k = by_column.len();
            let pega = |v: &Vec<bool>, i: usize| if v.len() == 1 { v[0] } else { v[i] };
            if (sort_options.descending.len() != 1 && sort_options.descending.len() != k)
                || (sort_options.nulls_last.len() != 1 && sort_options.nulls_last.len() != k)
            {
                return Err("opções de ordenação inconsistentes".to_string());
            }
            let chaves = by_column
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    Ok(ChaveOrdem {
                        expr: expr(e.node(), ex, &entrada_schema)?,
                        decrescente: pega(&sort_options.descending, i),
                        nulos_no_fim: pega(&sort_options.nulls_last, i),
                    })
                })
                .collect::<Traducao<Vec<_>>>()?;
            // O predicado dinâmico do top-k só serve para os scans pularem
            // dados; o resultado do slice não depende dele.
            let fatia = match slice {
                Some((offset, len, _)) => Some((*offset, *len)),
                None => sort_options.limit.map(|l| (0, l as usize)),
            };
            Ok(Plano::Ordena {
                entrada: Box::new(no(*input, lp, ex)?),
                chaves,
                fatia,
            })
        }
        IR::GroupBy {
            input,
            keys,
            aggs,
            schema,
            maintain_order,
            options,
            apply,
        } => {
            if apply.is_some() || options.is_rolling() || options.is_dynamic() {
                return Err("group_by dinâmico, rolling ou com apply".to_string());
            }
            let entrada_schema = schema_de(*input, lp);
            let chaves = keys
                .iter()
                .map(|k| {
                    Ok((
                        k.output_name().clone(),
                        expr(k.node(), ex, &entrada_schema)?,
                    ))
                })
                .collect::<Traducao<Vec<_>>>()?;
            if chaves.is_empty() {
                return Err("group_by sem chaves".to_string());
            }
            let aggs = aggs
                .iter()
                .map(|a| saida(a, schema, &entrada_schema, ex, true))
                .collect::<Traducao<Vec<_>>>()?;
            Ok(Plano::Agrupa {
                entrada: Box::new(no(*input, lp, ex)?),
                chaves,
                aggs,
                manter_ordem: *maintain_order,
                fatia: options.slice,
            })
        }
        IR::Join {
            input_left,
            input_right,
            schema,
            options,
        } => {
            let args = &options.args;
            let left_join = match args.how {
                JoinType::Inner => false,
                JoinType::Left => true,
                _ => return Err(format!("join {:?} não é suportado na GPU", args.how)),
            };
            if args.validation != JoinValidation::ManyToMany {
                return Err("join com validação de unicidade".to_string());
            }
            if matches!(
                args.maintain_order,
                polars::prelude::MaintainOrderJoin::Right
                    | polars::prelude::MaintainOrderJoin::RightLeft
            ) {
                return Err("join mantendo a ordem da direita".to_string());
            }
            if !args.should_coalesce() {
                return Err("join sem coalescer as chaves".to_string());
            }
            let JoinTypeOptionsIR::Equi {
                on,
                fused_predicate: None,
            } = &options.options
            else {
                return Err("join que não é de igualdade simples".to_string());
            };
            if on.is_empty() {
                return Err("join cruzado".to_string());
            }
            let schema_esq = schema_de(*input_left, lp);
            let schema_dir = schema_de(*input_right, lp);
            let mut chaves_esq = Vec::new();
            let mut chaves_dir = Vec::new();
            let mut nomes_chave_dir = Vec::new();
            for (l, r) in on {
                let (el, er) = (
                    expr(l.node(), ex, &schema_esq)?,
                    expr(r.node(), ex, &schema_dir)?,
                );
                let (Some(_), Some(nr)) = (el.como_coluna(), er.como_coluna()) else {
                    return Err("join com chave que não é coluna".to_string());
                };
                if el.dtype != er.dtype {
                    return Err("join com chaves de tipos diferentes".to_string());
                }
                nomes_chave_dir.push(nr.clone());
                chaves_esq.push(el);
                chaves_dir.push(er);
            }
            let colunas_dir: Vec<PlSmallStr> = schema_dir
                .iter_names()
                .filter(|n| !nomes_chave_dir.contains(n))
                .cloned()
                .collect();
            let nomes = nomes(schema);
            if nomes.len() != schema_esq.len() + colunas_dir.len() {
                return Err("schema do join fora do formato esperado".to_string());
            }
            Ok(Plano::Junta {
                esquerda: Box::new(no(*input_left, lp, ex)?),
                direita: Box::new(no(*input_right, lp, ex)?),
                chaves_esq,
                chaves_dir,
                left_join,
                nulos_iguais: args.nulls_equal,
                colunas_dir,
                nomes,
                fatia: args.slice,
            })
        }
        IR::Distinct { input, options } => {
            let manter = match options.keep_strategy {
                UniqueKeepStrategy::First | UniqueKeepStrategy::Any => Manter::Primeira,
                UniqueKeepStrategy::Last => Manter::Ultima,
                UniqueKeepStrategy::None => Manter::Nenhuma,
            };
            Ok(Plano::Distinto {
                entrada: Box::new(no(*input, lp, ex)?),
                subconjunto: options.subset.as_ref().map(|s| s.to_vec()),
                manter,
                fatia: options.slice,
            })
        }
        outro => Err(format!(
            "nó {} do plano não é suportado na GPU",
            <&'static str>::from(outro)
        )),
    }
}

fn nomes(schema: &SchemaRef) -> Vec<PlSmallStr> {
    schema.iter_names().cloned().collect()
}

fn e_agregacao(n: Node, ex: &Arena<AExpr>) -> bool {
    matches!(ex.get(n), AExpr::Agg(_) | AExpr::Len)
}

fn elementwise(e: &ExprIR, schema: &Schema, ex: &Arena<AExpr>) -> Traducao<(PlSmallStr, Expr)> {
    let x = expr(e.node(), ex, schema)?;
    if !x.le_coluna() {
        return Err("expressão sem coluna (escalar) num select por linha".to_string());
    }
    Ok((e.output_name().clone(), x))
}

fn saida(
    e: &ExprIR,
    schema: &SchemaRef,
    entrada: &Schema,
    ex: &Arena<AExpr>,
    em_grupo: bool,
) -> Traducao<Saida> {
    let nome = e.output_name().clone();
    let dtype = schema
        .get(&nome)
        .cloned()
        .ok_or_else(|| format!("saída '{nome}' ausente do schema"))?;
    Ok(Saida {
        agg: agregacao(e.node(), ex, entrada, em_grupo)?,
        nome,
        dtype,
    })
}

fn agregacao(n: Node, ex: &Arena<AExpr>, schema: &Schema, em_grupo: bool) -> Traducao<Agg> {
    let e = |n: &Node| expr(*n, ex, schema);
    match ex.get(n) {
        AExpr::Len => Ok(Agg::Linhas),
        AExpr::Agg(agg) => Ok(match agg {
            IRAggExpr::Sum {
                input,
                null_on_empty,
            } => Agg::Soma {
                expr: e(input)?,
                null_on_empty: *null_on_empty,
            },
            IRAggExpr::Mean(input) => Agg::Media { expr: e(input)? },
            IRAggExpr::Min {
                input,
                propagate_nans,
                propagate_nulls,
            } => Agg::Min {
                expr: e(input)?,
                propagate_nans: *propagate_nans,
                propagate_nulls: *propagate_nulls,
            },
            IRAggExpr::Max {
                input,
                propagate_nans,
                propagate_nulls,
            } => Agg::Max {
                expr: e(input)?,
                propagate_nans: *propagate_nans,
                propagate_nulls: *propagate_nulls,
            },
            IRAggExpr::Count {
                input,
                include_nulls,
            } => Agg::Contagem {
                expr: e(input)?,
                include_nulls: *include_nulls,
            },
            IRAggExpr::First(input) if em_grupo => Agg::Primeiro { expr: e(input)? },
            IRAggExpr::Last(input) if em_grupo => Agg::Ultimo { expr: e(input)? },
            outra => {
                return Err(format!(
                    "agregação {} não é suportada na GPU",
                    <&'static str>::from(outra)
                ));
            }
        }),
        outro => Err(format!(
            "expressão {} não é suportada na GPU",
            nome_expr(outro)
        )),
    }
}

fn dtype_de(n: Node, ex: &Arena<AExpr>, schema: &Schema) -> Traducao<DType> {
    let dt = ex
        .get(n)
        .to_dtype(&ToFieldContext::new(ex, schema))
        .map_err(|e| format!("tipo da expressão indisponível: {e}"))?;
    DType::de_polars(&dt).ok_or_else(|| format!("tipo {dt} não é representado na GPU"))
}

/// Traduz uma expressão elemento a elemento.
pub fn expr(n: Node, ex: &Arena<AExpr>, schema: &Schema) -> Traducao<Expr> {
    let dtype = dtype_de(n, ex, schema)?;
    let filho = |m: &Node| expr(*m, ex, schema).map(Box::new);
    let no = match ex.get(n) {
        AExpr::Column(nome) => No::Coluna(nome.clone()),
        AExpr::Literal(lv) => {
            if lv.is_null() {
                No::Literal(None)
            } else {
                let v = lv
                    .to_any_value()
                    .ok_or_else(|| "literal não escalar".to_string())?;
                No::Literal(Some(literal(&v)?))
            }
        }
        AExpr::BinaryExpr { left, op, right } => {
            No::Binaria(operador(*op), filho(left)?, filho(right)?)
        }
        AExpr::Cast {
            expr: e, options, ..
        } => {
            // `lit(None).cast(T)`: o literal interno tem dtype Null, que a GPU
            // não representa; o resultado é só um nulo do tipo de destino.
            if let AExpr::Literal(lv) = ex.get(*e)
                && lv.is_null()
            {
                return Ok(Expr {
                    dtype,
                    no: No::Literal(None),
                });
            }
            let modo = match options {
                CastOptions::Strict => Overflow::Estrito,
                CastOptions::NonStrict => Overflow::Nulo,
                CastOptions::Overflowing => Overflow::Wrap,
            };
            No::Cast(filho(e)?, modo)
        }
        AExpr::Ternary {
            predicate,
            truthy,
            falsy,
        } => {
            let p = filho(predicate)?;
            if p.dtype != DType::Bool {
                return Err("condição de when/then não booleana".to_string());
            }
            No::Ternaria(p, filho(truthy)?, filho(falsy)?)
        }
        AExpr::Function {
            input, function, ..
        } => {
            let op = match function {
                IRFunctionExpr::Boolean(b) => match b {
                    IRBooleanFunction::Not => Unaria::Not,
                    IRBooleanFunction::IsNull => Unaria::IsNull,
                    IRBooleanFunction::IsNotNull => Unaria::IsNotNull,
                    IRBooleanFunction::IsNan => Unaria::IsNan,
                    IRBooleanFunction::IsNotNan => Unaria::IsNotNan,
                    IRBooleanFunction::IsFinite => Unaria::IsFinite,
                    IRBooleanFunction::IsInfinite => Unaria::IsInfinite,
                    outra => return Err(format!("função booleana {outra} não é suportada na GPU")),
                },
                IRFunctionExpr::Negate => Unaria::Neg,
                outra => return Err(format!("função {outra} não é suportada na GPU")),
            };
            if input.len() != 1 {
                return Err("função com mais de um argumento".to_string());
            }
            let a = filho(&input[0].node())?;
            if matches!(
                op,
                Unaria::IsNan | Unaria::IsNotNan | Unaria::IsFinite | Unaria::IsInfinite
            ) && !a.dtype.is_float()
            {
                return Err("teste de float sobre coluna não float".to_string());
            }
            No::Unaria(op, a)
        }
        outro => {
            return Err(format!(
                "expressão {} não é suportada na GPU",
                nome_expr(outro)
            ));
        }
    };
    Ok(Expr { dtype, no })
}

fn literal(v: &AnyValue<'_>) -> Traducao<Lit> {
    Ok(match v {
        AnyValue::Boolean(b) => Lit::B(*b),
        AnyValue::Int8(x) => Lit::I(*x as i64),
        AnyValue::Int16(x) => Lit::I(*x as i64),
        AnyValue::Int32(x) => Lit::I(*x as i64),
        AnyValue::Int64(x) => Lit::I(*x),
        AnyValue::UInt8(x) => Lit::U(*x as u64),
        AnyValue::UInt16(x) => Lit::U(*x as u64),
        AnyValue::UInt32(x) => Lit::U(*x as u64),
        AnyValue::UInt64(x) => Lit::U(*x),
        AnyValue::Float32(x) => Lit::F(*x as f64),
        AnyValue::Float64(x) => Lit::F(*x),
        AnyValue::String(t) => Lit::S(t.to_string()),
        AnyValue::StringOwned(t) => Lit::S(t.to_string()),
        outro => return Err(format!("literal {outro} não é suportado na GPU")),
    })
}

fn operador(op: Operator) -> Op {
    match op {
        Operator::Plus => Op::Soma,
        Operator::Minus => Op::Sub,
        Operator::Multiply => Op::Mul,
        Operator::RustDivide => Op::Div,
        Operator::TrueDivide => Op::DivReal,
        Operator::FloorDivide => Op::DivPiso,
        Operator::Modulus => Op::Resto,
        Operator::Eq => Op::Eq,
        Operator::EqValidity => Op::EqNulo,
        Operator::NotEq => Op::Ne,
        Operator::NotEqValidity => Op::NeNulo,
        Operator::Lt => Op::Lt,
        Operator::LtEq => Op::Le,
        Operator::Gt => Op::Gt,
        Operator::GtEq => Op::Ge,
        Operator::And | Operator::LogicalAnd => Op::E,
        Operator::Or | Operator::LogicalOr => Op::Ou,
        Operator::Xor => Op::Xou,
    }
}

/// Nome da variante de uma `AExpr` (ela não deriva `IntoStaticStr`).
pub fn nome_expr(e: &AExpr) -> String {
    let texto = format!("{e:?}");
    let fim = texto
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .unwrap_or(texto.len());
    texto[..fim].to_string()
}
