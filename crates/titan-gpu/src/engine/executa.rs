//! Execução do [`Plano`] no dispositivo (o `evaluate`/`do_evaluate` do
//! cudf_polars).

use std::collections::HashMap;

use polars::prelude::{
    AnyValue, DataFrame, DataType, IntoColumn, NamedFrom, PlSmallStr, Scalar, Series,
};

use super::traduz::{Agg, Plano, Saida};
use crate::column::{Column, Table};
use crate::device::{Buffer, Device, ErroGpu, Resultado, TipoErro};
use crate::expr::{Expr, avaliar};
use crate::ops::agrupa::{PorGrupo, agrupar, ordem_de_aparicao, por_grupo, primeiras_linhas};
use crate::ops::junta::{distintas, juntar};
use crate::ops::ordena::{Chave, permutacao};
use crate::ops::reducao::{Estatisticas, Valor, estatisticas};
use crate::ops::reorganiza::{faixa, gather, indices_verdadeiros};

/// Executa o plano e devolve o resultado no host.
pub fn executar(dev: &Device, plano: &Plano) -> Resultado<DataFrame> {
    match plano {
        Plano::Agregacao { entrada, saidas } => agregar(dev, &tabela(dev, entrada)?, saidas),
        outro => tabela(dev, outro)?.para_dataframe(dev),
    }
}

fn interno(msg: String) -> ErroGpu {
    ErroGpu::novo(TipoErro::Interno, msg)
}

/// O `slice_offsets` do Polars: offset negativo conta do fim, e o resultado
/// é recortado aos limites.
fn fatia(offset: i64, len: usize, altura: usize) -> (usize, usize) {
    let inicio = if offset < 0 {
        offset.saturating_add_unsigned(altura as u64)
    } else {
        offset
    };
    let fim = inicio.saturating_add_unsigned(len as u64);
    let h = altura as i64;
    let (a, b) = (inicio.clamp(0, h), fim.clamp(0, h));
    (a as usize, (b - a) as usize)
}

/// Aplica `indices` (m linhas) a todas as colunas.
fn reordenar(dev: &Device, t: &Table, indices: &Buffer, m: usize) -> Resultado<Table> {
    let colunas = t
        .colunas
        .iter()
        .map(|(nome, c)| Ok((nome.clone(), gather(dev, c, indices, m)?)))
        .collect::<Resultado<Vec<_>>>()?;
    Ok(Table { colunas })
}

/// Avalia um plano que produz linhas como [`Table`] no dispositivo.
fn tabela(dev: &Device, plano: &Plano) -> Resultado<Table> {
    match plano {
        Plano::Scan { df, colunas } => Table::de_dataframe(dev, df, colunas.as_deref()),
        Plano::Projecao { entrada, colunas } => {
            let t = tabela(dev, entrada)?;
            let colunas = colunas
                .iter()
                .map(|nome| {
                    let c = t
                        .coluna(nome)
                        .ok_or_else(|| interno(format!("coluna '{nome}' ausente da projeção")))?;
                    Ok((nome.clone(), c.clone()))
                })
                .collect::<Resultado<Vec<_>>>()?;
            Ok(Table { colunas })
        }
        Plano::Filtro { entrada, predicado } => {
            let t = tabela(dev, entrada)?;
            let p = avaliar(dev, &t, &[predicado])?.remove(0);
            let (idx, m) = indices_verdadeiros(dev, &p)?;
            reordenar(dev, &t, &idx, m)
        }
        Plano::Selecao { entrada, saidas } => {
            let t = tabela(dev, entrada)?;
            let exprs: Vec<&Expr> = saidas.iter().map(|(_, e)| e).collect();
            let colunas = avaliar(dev, &t, &exprs)?;
            Ok(Table {
                colunas: saidas.iter().map(|(n, _)| n.clone()).zip(colunas).collect(),
            })
        }
        Plano::Colunas {
            entrada,
            novas,
            ordem,
        } => {
            let t = tabela(dev, entrada)?;
            let exprs: Vec<&Expr> = novas.iter().map(|(_, e)| e).collect();
            let calculadas = avaliar(dev, &t, &exprs)?;
            let mut por_nome: HashMap<PlSmallStr, Column> = t.colunas.into_iter().collect();
            for ((nome, _), c) in novas.iter().zip(calculadas) {
                por_nome.insert(nome.clone(), c);
            }
            let colunas = ordem
                .iter()
                .map(|nome| {
                    let c = por_nome.get(nome).ok_or_else(|| {
                        interno(format!("coluna '{nome}' ausente do with_columns"))
                    })?;
                    Ok((nome.clone(), c.clone()))
                })
                .collect::<Resultado<Vec<_>>>()?;
            Ok(Table { colunas })
        }
        Plano::Fatia {
            entrada,
            offset,
            len,
        } => {
            let t = tabela(dev, entrada)?;
            let (inicio, m) = fatia(*offset, *len, t.altura());
            let idx = faixa(dev, inicio, m)?;
            reordenar(dev, &t, &idx, m)
        }
        Plano::Ordena {
            entrada,
            chaves,
            fatia: recorte,
        } => {
            let t = tabela(dev, entrada)?;
            let n = t.altura();
            let exprs: Vec<&Expr> = chaves.iter().map(|c| &c.expr).collect();
            let colunas = avaliar(dev, &t, &exprs)?;
            let ordem: Vec<Chave<'_>> = chaves
                .iter()
                .zip(&colunas)
                .map(|(c, coluna)| Chave {
                    coluna,
                    decrescente: c.decrescente,
                    nulos_no_fim: c.nulos_no_fim,
                })
                .collect();
            let perm = permutacao(dev, n, &ordem)?;
            match recorte {
                None => reordenar(dev, &t, &perm, n),
                Some((offset, len)) => {
                    let (inicio, m) = fatia(*offset, *len, n);
                    let idx = dev.alocar_de::<u32>(m)?;
                    dev.copiar(&perm, inicio * 4, &idx, 0, m * 4)?;
                    reordenar(dev, &t, &idx, m)
                }
            }
        }
        Plano::Agregacao { .. } => {
            Err(ErroGpu::nao_suportado("agregação como entrada de outro nó"))
        }
        Plano::Agrupa {
            entrada,
            chaves,
            aggs,
            manter_ordem,
            fatia: recorte,
        } => {
            let t = tabela(dev, entrada)?;
            let resultado = agrupar_tabela(dev, &t, chaves, aggs, *manter_ordem)?;
            recortar(dev, resultado, *recorte)
        }
        Plano::Junta {
            esquerda,
            direita,
            chaves_esq,
            chaves_dir,
            left_join,
            nulos_iguais,
            colunas_dir,
            nomes,
            fatia: recorte,
        } => {
            let te = tabela(dev, esquerda)?;
            let td = tabela(dev, direita)?;
            let ke = avaliar(dev, &te, &chaves_esq.iter().collect::<Vec<_>>())?;
            let kd = avaliar(dev, &td, &chaves_dir.iter().collect::<Vec<_>>())?;
            let pares = juntar(dev, &ke, &kd, *left_join, *nulos_iguais)?;
            let m = pares.quantidade;
            let mut colunas = Vec::with_capacity(nomes.len());
            let mut nome = nomes.iter();
            for (_, c) in &te.colunas {
                colunas.push((
                    nome.next().unwrap().clone(),
                    gather(dev, c, &pares.esquerda, m)?,
                ));
            }
            for n in colunas_dir {
                let c = td
                    .coluna(n)
                    .ok_or_else(|| interno(format!("coluna '{n}' ausente da direita do join")))?;
                colunas.push((
                    nome.next().unwrap().clone(),
                    gather(dev, c, &pares.direita, m)?,
                ));
            }
            recortar(dev, Table { colunas }, *recorte)
        }
        Plano::Distinto {
            entrada,
            subconjunto,
            manter,
            fatia: recorte,
        } => {
            let t = tabela(dev, entrada)?;
            let chaves: Vec<&Column> = match subconjunto {
                None => t.colunas.iter().map(|(_, c)| c).collect(),
                Some(nomes) => nomes
                    .iter()
                    .map(|n| {
                        t.coluna(n)
                            .ok_or_else(|| interno(format!("coluna '{n}' ausente do unique")))
                    })
                    .collect::<Resultado<_>>()?,
            };
            if chaves.is_empty() {
                return Err(ErroGpu::nao_suportado("unique sem colunas"));
            }
            let (idx, m) = distintas(dev, &chaves, *manter)?;
            recortar(dev, reordenar(dev, &t, &idx, m)?, *recorte)
        }
    }
}

/// Aplica um `slice` opcional ao resultado.
fn recortar(dev: &Device, t: Table, recorte: Option<(i64, usize)>) -> Resultado<Table> {
    match recorte {
        None => Ok(t),
        Some((offset, len)) => {
            let (inicio, m) = fatia(offset, len, t.altura());
            let idx = faixa(dev, inicio, m)?;
            reordenar(dev, &t, &idx, m)
        }
    }
}

/// `group_by(chaves).agg(aggs)`: chaves e agregações na ordem do schema do
/// Polars (chaves primeiro).
fn agrupar_tabela(
    dev: &Device,
    t: &Table,
    chaves: &[(PlSmallStr, Expr)],
    aggs: &[Saida],
    manter_ordem: bool,
) -> Resultado<Table> {
    let exprs_chave: Vec<&Expr> = chaves.iter().map(|(_, e)| e).collect();
    let colunas_chave = avaliar(dev, t, &exprs_chave)?;
    let refs: Vec<&Column> = colunas_chave.iter().collect();
    let grupos = agrupar(dev, &refs)?;
    let g = grupos.quantidade;

    // Ordem de saída dos grupos: por chave (natural) ou por aparição.
    let ordem_dev = if manter_ordem {
        ordem_de_aparicao(dev, &grupos)?
    } else {
        faixa(dev, 0, g)?
    };
    let ordem: Vec<u32> = dev.ler(&ordem_dev, 0, g)?;
    let primeiras = primeiras_linhas(dev, &grupos)?;
    let primeiras_col = Column::nova(crate::DType::U32, g, primeiras, None, 0);
    let linhas_chave = gather(dev, &primeiras_col, &ordem_dev, g)?;

    let mut colunas = Vec::new();
    for ((nome, _), c) in chaves.iter().zip(&colunas_chave) {
        colunas.push((nome.clone(), gather(dev, c, linhas_chave.dados(), g)?));
    }

    let mut distintas: Vec<&Expr> = Vec::new();
    for a in aggs {
        if let Some(e) = a.agg.expr()
            && !distintas.contains(&e)
        {
            distintas.push(e);
        }
    }
    let valores = avaliar(dev, t, &distintas)?;
    let mut stats: Vec<Option<PorGrupo>> = (0..distintas.len()).map(|_| None).collect();
    let mut tamanhos: Option<Vec<u32>> = None;
    for a in aggs {
        let serie = match a.agg.expr() {
            None => {
                if tamanhos.is_none() {
                    let ini: Vec<u32> = dev.ler(&grupos.inicios, 0, g + 1)?;
                    tamanhos = Some(ini.windows(2).map(|w| w[1] - w[0]).collect());
                }
                let tam = tamanhos.as_ref().unwrap();
                let v: Vec<u64> = ordem.iter().map(|&i| tam[i as usize] as u64).collect();
                Series::new(a.nome.clone(), v)
            }
            Some(e) => {
                let i = distintas.iter().position(|d| *d == e).unwrap();
                if stats[i].is_none() {
                    stats[i] = Some(por_grupo(dev, &grupos, &valores[i])?);
                }
                serie_grupo(
                    &a.nome,
                    &a.agg,
                    stats[i].as_ref().unwrap(),
                    valores[i].dtype(),
                    &ordem,
                )
            }
        };
        let serie = serie.strict_cast(&a.dtype).map_err(|e| {
            ErroGpu::nao_suportado(format!("resultado não cabe em {}: {e}", a.dtype))
        })?;
        colunas.push((a.nome.clone(), Column::de_series(dev, &serie)?));
    }
    Ok(Table { colunas })
}

/// Série de uma agregação por grupo, a partir das estatísticas no host.
fn serie_grupo(
    nome: &PlSmallStr,
    agg: &Agg,
    s: &PorGrupo,
    d: crate::DType,
    ordem: &[u32],
) -> Series {
    let inteiro = d.is_inteiro() || d == crate::DType::Bool;
    let com_sinal = d.is_signed() && inteiro;
    let por = |f: &dyn Fn(usize) -> Option<f64>| -> Series {
        Series::new(
            nome.clone(),
            ordem.iter().map(|&g| f(g as usize)).collect::<Vec<_>>(),
        )
    };
    let por_i = |f: &dyn Fn(usize) -> Option<i128>| -> Series {
        if com_sinal {
            Series::new(
                nome.clone(),
                ordem
                    .iter()
                    .map(|&g| f(g as usize).map(|v| v as i64))
                    .collect::<Vec<_>>(),
            )
        } else {
            Series::new(
                nome.clone(),
                ordem
                    .iter()
                    .map(|&g| f(g as usize).map(|v| v as u64))
                    .collect::<Vec<_>>(),
            )
        }
    };
    let extremo = |g: usize, nans: bool, nulls: bool, v: Option<f64>, vi: Option<i128>| {
        let nulos = s.tamanhos[g] - s.validos[g];
        if nulls && nulos > 0 {
            return (None, None);
        }
        let tem = s.validos[g] > s.nans[g];
        if s.nans[g] > 0 && (nans || !tem) {
            return (Some(f64::NAN), None);
        }
        if tem { (v, vi) } else { (None, None) }
    };
    match *agg {
        Agg::Soma { null_on_empty, .. } => {
            let vazio = |g: usize| null_on_empty && s.validos[g] == 0;
            if inteiro {
                por_i(&|g| {
                    if vazio(g) {
                        None
                    } else if com_sinal {
                        Some(s.soma_u[g] as i64 as i128)
                    } else {
                        Some(s.soma_u[g] as i128)
                    }
                })
            } else {
                por(&|g| if vazio(g) { None } else { Some(s.soma_f[g]) })
            }
        }
        Agg::Media { .. } => por(&|g| {
            (s.validos[g] > 0).then(|| {
                let soma = if !inteiro {
                    s.soma_f[g]
                } else if com_sinal {
                    s.soma_u[g] as i64 as f64
                } else {
                    s.soma_u[g] as f64
                };
                soma / s.validos[g] as f64
            })
        }),
        Agg::Min {
            propagate_nans,
            propagate_nulls,
            ..
        }
        | Agg::Max {
            propagate_nans,
            propagate_nulls,
            ..
        } => {
            let min = matches!(agg, Agg::Min { .. });
            if inteiro {
                por_i(&|g| {
                    let vi = if min { s.min_i[g] } else { s.max_i[g] };
                    extremo(g, propagate_nans, propagate_nulls, None, Some(vi)).1
                })
            } else {
                por(&|g| {
                    let v = if min { s.min[g] } else { s.max[g] };
                    extremo(g, propagate_nans, propagate_nulls, Some(v), None).0
                })
            }
        }
        Agg::Contagem { include_nulls, .. } => Series::new(
            nome.clone(),
            ordem
                .iter()
                .map(|&g| {
                    let g = g as usize;
                    if include_nulls {
                        s.tamanhos[g] as u64
                    } else {
                        s.validos[g] as u64
                    }
                })
                .collect::<Vec<_>>(),
        ),
        Agg::Primeiro { .. } | Agg::Ultimo { .. } => {
            let primeiro = matches!(agg, Agg::Primeiro { .. });
            let ok = |g: usize| if primeiro { s.primeiro_ok[g] } else { s.ultimo_ok[g] } != 0;
            if inteiro {
                por_i(&|g| {
                    ok(g).then(|| {
                        if primeiro {
                            s.primeiro_i[g]
                        } else {
                            s.ultimo_i[g]
                        }
                    })
                })
            } else {
                por(&|g| ok(g).then(|| if primeiro { s.primeiro[g] } else { s.ultimo[g] }))
            }
        }
        Agg::Linhas => unreachable!("tratado antes"),
    }
}

/// `select` de agregações: uma linha. As expressões distintas são avaliadas
/// num kernel só, e cada coluna resultante tem as estatísticas calculadas uma
/// vez, por mais agregações que a usem.
fn agregar(dev: &Device, t: &Table, saidas: &[Saida]) -> Resultado<DataFrame> {
    let mut distintas: Vec<&Expr> = Vec::new();
    for s in saidas {
        if let Some(e) = s.agg.expr()
            && !distintas.contains(&e)
        {
            distintas.push(e);
        }
    }
    let colunas = avaliar(dev, t, &distintas)?;
    let mut stats: Vec<Option<Estatisticas>> = vec![None; distintas.len()];
    let mut saida_cols = Vec::with_capacity(saidas.len());
    for s in saidas {
        let valor = match s.agg.expr() {
            None => AnyValue::UInt64(t.altura() as u64),
            Some(e) => {
                let i = distintas.iter().position(|d| *d == e).unwrap();
                if stats[i].is_none() {
                    stats[i] = Some(estatisticas(dev, &colunas[i])?);
                }
                valor_agregado(&s.agg, stats[i].as_ref().unwrap())
            }
        };
        saida_cols.push(escalar(&s.nome, valor, &s.dtype)?.into_column());
    }
    DataFrame::new(1, saida_cols).map_err(|e| interno(e.to_string()))
}

fn de_valor(v: Valor) -> AnyValue<'static> {
    match v {
        Valor::I(x) => AnyValue::Int64(x),
        Valor::U(x) => AnyValue::UInt64(x),
        Valor::F(x) => AnyValue::Float64(x),
    }
}

fn valor_agregado(agg: &Agg, e: &Estatisticas) -> AnyValue<'static> {
    match *agg {
        Agg::Soma { null_on_empty, .. } => {
            if null_on_empty && e.validos == 0 {
                AnyValue::Null
            } else {
                de_valor(e.soma())
            }
        }
        Agg::Media { .. } => e.media().map_or(AnyValue::Null, AnyValue::Float64),
        Agg::Min {
            propagate_nans,
            propagate_nulls,
            ..
        } => e
            .minimo(propagate_nans, propagate_nulls)
            .map_or(AnyValue::Null, de_valor),
        Agg::Max {
            propagate_nans,
            propagate_nulls,
            ..
        } => e
            .maximo(propagate_nans, propagate_nulls)
            .map_or(AnyValue::Null, de_valor),
        Agg::Contagem { include_nulls, .. } => AnyValue::UInt64(e.contagem(include_nulls)),
        Agg::Primeiro { .. } | Agg::Ultimo { .. } | Agg::Linhas => unreachable!("tratado antes"),
    }
}

/// Série de uma linha com `valor` convertido para o dtype que o Polars
/// prometeu no schema da consulta.
fn escalar(nome: &PlSmallStr, valor: AnyValue<'static>, dtype: &DataType) -> Resultado<Series> {
    if valor.is_null() {
        return Ok(Scalar::new(dtype.clone(), AnyValue::Null).into_series(nome.clone()));
    }
    let origem = valor.dtype();
    Scalar::new(origem, valor)
        .into_series(nome.clone())
        .strict_cast(dtype)
        .map_err(|e| ErroGpu::nao_suportado(format!("resultado não cabe em {dtype}: {e}")))
}
