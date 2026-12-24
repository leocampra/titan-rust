//! A árvore de consulta e o SQL de cada dialeto.
//!
//! O programa nunca escreve SQL: o código gerado monta uma [`Consulta`] (ou
//! uma [`Insercao`], [`Atualizacao`], [`Exclusao`]) com os nomes da
//! [`Tabela`] e os valores do programa, e daqui sai o texto com os
//! marcadores e a lista de parâmetros. Nenhum valor é concatenado no SQL.

use crate::Dialeto;
use crate::dialeto::{DialetoDeConsulta, Parte, padrao_de_busca, padrao_de_texto};
use crate::tipos::{Param, para_param};
use crate::{ErroDeBanco, Linha, Tabela, TipoDb, Valor};

/// O SQL pronto: o texto e os parâmetros na ordem dos marcadores.
#[derive(Clone, Debug, PartialEq)]
pub struct Sql {
    pub texto: String,
    pub parametros: Vec<Param>,
}

/// Uma expressão da DSL de colunas.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Coluna(&'static str),
    Valor(Valor),
    Compara(Box<Expr>, Comparacao, Box<Expr>),
    E(Vec<Expr>),
    Ou(Vec<Expr>),
    Nao(Box<Expr>),
    /// `coluna == nil`.
    Nulo(Box<Expr>),
    Contem(Box<Expr>, String),
    ComecaCom(Box<Expr>, String),
    /// Contém, sem ligar para maiúsculas nem acentos: a caixa de busca.
    Procura(Box<Expr>, String),
    Em(Box<Expr>, Vec<Valor>),
    Entre(Box<Expr>, Valor, Valor),
    Parte(Parte, Box<Expr>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comparacao {
    Igual,
    Diferente,
    Menor,
    MenorIgual,
    Maior,
    MaiorIgual,
}

impl Comparacao {
    fn sql(self) -> &'static str {
        match self {
            Comparacao::Igual => "=",
            Comparacao::Diferente => "<>",
            Comparacao::Menor => "<",
            Comparacao::MenorIgual => "<=",
            Comparacao::Maior => ">",
            Comparacao::MaiorIgual => ">=",
        }
    }
}

/// O que um `SELECT` devolve.
#[derive(Clone, Debug, PartialEq)]
pub enum Selecao {
    /// Todas as colunas da tabela, na ordem dela.
    Linhas,
    /// `COUNT(*)`.
    Contar,
    /// Se há alguma linha (`SELECT 1 ... LIMIT 1`).
    Existe,
    /// `selecionar` e as agregações soltas; com `grupos`, um por grupo.
    Itens(Vec<Item>),
}

/// Um item de `selecionar`, com o tipo do valor que sai.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Expr(Expr),
    Agregado(Funcao, Option<Expr>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Funcao {
    /// Do tipo da coluna, 0 sem linhas.
    Soma,
    /// Sempre float, `nil` sem linhas.
    Media,
    Minimo,
    Maximo,
    /// `COUNT(*)` sem expressão.
    Contar,
}

/// Por onde ordenar.
#[derive(Clone, Debug, PartialEq)]
pub enum Alvo {
    Coluna(&'static str),
    /// O n-ésimo item de `selecionar` (a partir de 0).
    Item(usize),
    /// Uma parte de data ou uma agregação (`ordenar_desc(soma(valor))`):
    /// se for também um item de `selecionar`, a ordem usa o nome dele.
    Calculo(Item),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ordem {
    pub alvo: Alvo,
    pub decrescente: bool,
}

/// Um `SELECT` sobre uma tabela.
#[derive(Clone, Debug, PartialEq)]
pub struct Consulta {
    pub tabela: &'static Tabela,
    pub filtro: Option<Expr>,
    pub ordem: Vec<Ordem>,
    pub limite: Option<i64>,
    pub deslocamento: Option<i64>,
    /// `GROUP BY`: com grupos, a seleção é de itens.
    pub grupos: Vec<Expr>,
    pub selecao: Selecao,
    /// As relações de `com(...)` (T151): não mudam o SQL desta consulta;
    /// cada uma é carregada depois, numa consulta a mais (ver
    /// [`crate::Modelo::carrega`]).
    pub com: Vec<&'static str>,
}

impl Consulta {
    pub fn de(tabela: &'static Tabela) -> Consulta {
        Consulta {
            tabela,
            filtro: None,
            ordem: Vec::new(),
            limite: None,
            deslocamento: None,
            grupos: Vec::new(),
            selecao: Selecao::Linhas,
            com: Vec::new(),
        }
    }

    // Os passos da consulta, na ordem em que o programa Titan os encadeia
    // (`Produto.onde(...).ordenar(nome)`). Nenhum toca o banco.

    /// `onde`: soma-se aos filtros que já havia, com `E`.
    pub fn onde(mut self, e: Expr) -> Consulta {
        self.filtro = Some(match self.filtro.take() {
            None => e,
            Some(Expr::E(mut partes)) => {
                partes.push(e);
                Expr::E(partes)
            }
            Some(f) => Expr::E(vec![f, e]),
        });
        self
    }

    /// `ordenar` e `ordenar_desc`: entra depois das ordens que já havia.
    pub fn ordenar(mut self, alvo: Alvo, decrescente: bool) -> Consulta {
        self.ordem.push(Ordem { alvo, decrescente });
        self
    }

    /// `limite(n)`: um `n` negativo vale 0.
    pub fn limite(mut self, n: i64) -> Consulta {
        self.limite = Some(n.max(0));
        self
    }

    /// `pagina(n, tamanho)`, a partir da página 1. A página abaixo de 1 é a
    /// 1, e o tamanho negativo é 0: o número costuma vir da URL, e uma
    /// página que não existe não é erro do servidor.
    pub fn pagina(mut self, n: i64, tamanho: i64) -> Consulta {
        let tamanho = tamanho.max(0);
        self.limite = Some(tamanho);
        self.deslocamento = Some((n.max(1) - 1).saturating_mul(tamanho));
        self
    }

    /// `agrupar(...)`: os grupos se somam aos que já havia.
    pub fn agrupar(mut self, grupos: Vec<Expr>) -> Consulta {
        self.grupos.extend(grupos);
        self
    }

    /// `com(categoria, itens)`: as relações que vêm junto com as linhas.
    pub fn com(mut self, relacoes: &[&'static str]) -> Consulta {
        for r in relacoes {
            if !self.com.contains(r) {
                self.com.push(r);
            }
        }
        self
    }

    /// O que o `GROUP BY` exige, nos três bancos: cada item e cada ordem é
    /// um grupo ou uma agregação; sem grupos, os itens são todos agregações
    /// (uma linha) ou nenhum (uma projeção). O checker já garante quase
    /// tudo; o que sobra é a ordem dada antes do `agrupar`.
    fn confere_grupos(&self) -> Result<(), ErroDeBanco> {
        let agrupado = |e: &Expr| self.grupos.contains(e);
        let item_ok = |i: &Item| match i {
            Item::Agregado(..) => true,
            Item::Expr(e) => agrupado(e),
        };
        if self.grupos.is_empty() {
            if let Selecao::Itens(itens) = &self.selecao {
                let agregados = itens.iter().filter(|i| matches!(i, Item::Agregado(..))).count();
                if agregados != 0 && agregados != itens.len() {
                    return Err(ErroDeBanco::Valor(
                        "sem `agrupar`, `selecionar` leva só agregações ou só colunas.".into(),
                    ));
                }
            }
            return Ok(());
        }
        let Selecao::Itens(itens) = &self.selecao else {
            return Err(ErroDeBanco::Valor(
                "uma consulta agrupada termina em `selecionar`.".into(),
            ));
        };
        if !itens.iter().all(item_ok) {
            return Err(ErroDeBanco::Valor(
                "numa consulta agrupada, cada campo de `selecionar` é um grupo ou uma agregação.".into(),
            ));
        }
        for o in &self.ordem {
            let ok = match &o.alvo {
                Alvo::Coluna(c) => agrupado(&Expr::Coluna(c)),
                Alvo::Item(_) => true,
                Alvo::Calculo(i) => item_ok(i),
            };
            if !ok {
                return Err(ErroDeBanco::Valor(
                    "numa consulta agrupada, ordene por um grupo ou por uma agregação.".into(),
                ));
            }
        }
        Ok(())
    }

    /// Uma linha que o banco devolveu para esta consulta, já nos tipos de
    /// [`Consulta::tipos_da_linha`]. A média de uma coluna exata chega
    /// como o texto "soma/contagem" e é dividida aqui (ver
    /// `Escritor::item`).
    pub fn le_linha(&self, linha: &Linha, dialeto: Dialeto) -> Result<Vec<Valor>, ErroDeBanco> {
        let tipos = self.tipos_da_linha()?;
        let itens = match &self.selecao {
            Selecao::Itens(itens) => &itens[..],
            _ => &[],
        };
        let mut valores = Vec::with_capacity(tipos.len());
        for (i, tipo) in tipos.into_iter().enumerate() {
            let escala = match itens.get(i) {
                Some(item) => escala_da_media(self.tabela, item)?,
                None => None,
            };
            valores.push(match escala {
                // O decimal do SQLite é o inteiro escalado; nos outros, a
                // soma já vem com as casas.
                Some(casas) => media_do_texto(
                    linha.valor(i, TipoDb::Texto { maximo: None })?,
                    if dialeto == Dialeto::Sqlite { casas } else { 0 },
                )?,
                None => linha.valor(i, tipo)?,
            });
        }
        Ok(valores)
    }

    /// O tipo de cada coluna que a linha lida traz, na ordem.
    pub fn tipos_da_linha(&self) -> Result<Vec<TipoDb>, ErroDeBanco> {
        Ok(match &self.selecao {
            Selecao::Linhas => self.tabela.colunas.iter().map(|c| c.tipo).collect(),
            Selecao::Contar => vec![TipoDb::Inteiro],
            // Só importa se veio linha: o `1` é INT4 no Postgres e INT
            // UNSIGNED no MySQL, e não há o que ler.
            Selecao::Existe => Vec::new(),
            Selecao::Itens(itens) => {
                let mut tipos = Vec::with_capacity(itens.len());
                for item in itens {
                    tipos.push(tipo_do_item(self.tabela, item)?);
                }
                tipos
            }
        })
    }

    pub fn sql(&self, dialeto: Dialeto) -> Result<Sql, ErroDeBanco> {
        self.confere_grupos()?;
        let mut e = Escritor::novo(dialeto, self.tabela);
        e.texto.push_str("SELECT ");
        match &self.selecao {
            Selecao::Linhas => {
                let colunas: Vec<String> = self
                    .tabela
                    .colunas
                    .iter()
                    .map(|c| dialeto.cita(c.nome))
                    .collect();
                e.texto.push_str(&colunas.join(", "));
            }
            Selecao::Contar => e.texto.push_str("COUNT(*)"),
            Selecao::Existe => e.texto.push('1'),
            Selecao::Itens(itens) => {
                for (i, item) in itens.iter().enumerate() {
                    if i > 0 {
                        e.texto.push_str(", ");
                    }
                    e.item(item)?;
                    e.texto.push_str(" AS ");
                    e.texto.push_str(&dialeto.cita(&format!("i{i}")));
                }
            }
        }
        e.texto.push_str(" FROM ");
        e.texto.push_str(&dialeto.cita(self.tabela.nome));
        e.filtro(self.filtro.as_ref())?;
        if !self.grupos.is_empty() {
            e.texto.push_str(" GROUP BY ");
            for (i, g) in self.grupos.iter().enumerate() {
                if i > 0 {
                    e.texto.push_str(", ");
                }
                e.expr(g)?;
            }
        }
        if !matches!(self.selecao, Selecao::Contar | Selecao::Existe) && !self.ordem.is_empty() {
            e.texto.push_str(" ORDER BY ");
            for (i, o) in self.ordem.iter().enumerate() {
                if i > 0 {
                    e.texto.push_str(", ");
                }
                e.ordem(o, &self.selecao)?;
            }
        }
        let limite = match self.selecao {
            Selecao::Existe => Some(1),
            Selecao::Contar => None,
            _ => self.limite,
        };
        if let Some(n) = limite {
            e.texto.push_str(" LIMIT ");
            e.marcador(Param::Inteiro(n));
        }
        if let Some(n) = self
            .deslocamento
            .filter(|_| !matches!(self.selecao, Selecao::Contar | Selecao::Existe))
        {
            if limite.is_none() {
                // O MySQL e o SQLite não têm `OFFSET` sem `LIMIT`.
                e.texto.push_str(" LIMIT ");
                e.marcador(Param::Inteiro(i64::MAX));
            }
            e.texto.push_str(" OFFSET ");
            e.marcador(Param::Inteiro(n));
        }
        Ok(e.fim())
    }
}

/// `INSERT`: devolve o `id` gerado (`RETURNING` no Postgres e no SQLite; o
/// MySQL lê o `LAST_INSERT_ID` da resposta).
#[derive(Clone, Debug, PartialEq)]
pub struct Insercao {
    pub tabela: &'static Tabela,
    pub valores: Vec<(&'static str, Valor)>,
}

impl Insercao {
    pub fn sql(&self, dialeto: Dialeto) -> Result<Sql, ErroDeBanco> {
        let mut e = Escritor::novo(dialeto, self.tabela);
        e.texto.push_str("INSERT INTO ");
        e.texto.push_str(&dialeto.cita(self.tabela.nome));
        if self.valores.is_empty() {
            e.texto.push_str(match dialeto {
                Dialeto::Mysql => " () VALUES ()",
                Dialeto::Postgres | Dialeto::Sqlite => " DEFAULT VALUES",
            });
        } else {
            let colunas: Vec<String> = self.valores.iter().map(|(c, _)| dialeto.cita(c)).collect();
            e.texto
                .push_str(&format!(" ({}) VALUES (", colunas.join(", ")));
            for (i, (coluna, valor)) in self.valores.iter().enumerate() {
                if i > 0 {
                    e.texto.push_str(", ");
                }
                e.valor_da_coluna(coluna, valor)?;
            }
            e.texto.push(')');
        }
        // A tabela de ligação (T151) não tem `id`: grava-se com `executa`.
        if dialeto != Dialeto::Mysql && self.tabela.coluna("id").is_some() {
            e.texto.push_str(" RETURNING ");
            e.texto.push_str(&dialeto.cita("id"));
        }
        Ok(e.fim())
    }
}

/// `UPDATE ... SET ... WHERE ...`.
#[derive(Clone, Debug, PartialEq)]
pub struct Atualizacao {
    pub tabela: &'static Tabela,
    pub valores: Vec<(&'static str, Valor)>,
    pub filtro: Option<Expr>,
}

impl Atualizacao {
    pub fn sql(&self, dialeto: Dialeto) -> Result<Sql, ErroDeBanco> {
        if self.valores.is_empty() {
            return Err(ErroDeBanco::Valor(
                "uma atualização precisa de ao menos um campo.".into(),
            ));
        }
        let mut e = Escritor::novo(dialeto, self.tabela);
        e.texto.push_str("UPDATE ");
        e.texto.push_str(&dialeto.cita(self.tabela.nome));
        e.texto.push_str(" SET ");
        for (i, (coluna, valor)) in self.valores.iter().enumerate() {
            if i > 0 {
                e.texto.push_str(", ");
            }
            e.texto.push_str(&dialeto.cita(coluna));
            e.texto.push_str(" = ");
            e.valor_da_coluna(coluna, valor)?;
        }
        e.filtro(self.filtro.as_ref())?;
        Ok(e.fim())
    }
}

/// `DELETE FROM ... WHERE ...`.
#[derive(Clone, Debug, PartialEq)]
pub struct Exclusao {
    pub tabela: &'static Tabela,
    pub filtro: Option<Expr>,
}

impl Exclusao {
    pub fn sql(&self, dialeto: Dialeto) -> Result<Sql, ErroDeBanco> {
        let mut e = Escritor::novo(dialeto, self.tabela);
        e.texto.push_str("DELETE FROM ");
        e.texto.push_str(&dialeto.cita(self.tabela.nome));
        e.filtro(self.filtro.as_ref())?;
        Ok(e.fim())
    }
}

/// O tipo que uma expressão tem no banco, quando se sabe: uma coluna, uma
/// parte de data. Um valor solto toma o tipo do outro lado da comparação.
fn tipo_da_expr(tabela: &Tabela, expr: &Expr) -> Result<Option<TipoDb>, ErroDeBanco> {
    Ok(match expr {
        Expr::Coluna(nome) => Some(coluna(tabela, nome)?.tipo),
        Expr::Parte(..) => Some(TipoDb::Inteiro),
        Expr::Valor(v) => tipo_do_valor(v),
        _ => Some(TipoDb::Booleano),
    })
}

fn tipo_do_valor(v: &Valor) -> Option<TipoDb> {
    match v {
        Valor::Nulo => None,
        Valor::Inteiro(_) => Some(TipoDb::Inteiro),
        Valor::Float(_) => Some(TipoDb::Float),
        Valor::Texto(_) => Some(TipoDb::Texto { maximo: None }),
        Valor::Booleano(_) => Some(TipoDb::Booleano),
        Valor::Decimal(d) => Some(TipoDb::Decimal { casas: d.casas() }),
        Valor::Data(_) => Some(TipoDb::Data),
        Valor::DataHora(_) => Some(TipoDb::DataHora),
    }
}

fn tipo_do_item(tabela: &Tabela, item: &Item) -> Result<TipoDb, ErroDeBanco> {
    match item {
        Item::Expr(e) => Ok(tipo_da_expr(tabela, e)?.unwrap_or(TipoDb::Inteiro)),
        Item::Agregado(Funcao::Contar, _) => Ok(TipoDb::Inteiro),
        Item::Agregado(Funcao::Media, _) => Ok(TipoDb::Float),
        Item::Agregado(_, Some(e)) => Ok(tipo_da_expr(tabela, e)?.unwrap_or(TipoDb::Inteiro)),
        Item::Agregado(f, None) => Err(ErroDeBanco::Valor(format!("{f:?} precisa de uma coluna."))),
    }
}

/// `Some(casas)` quando o item é a média de uma coluna exata (inteiro,
/// decimal, parte de data): o banco devolve soma e contagem, e a divisão é
/// do [`media_do_texto`]. A média de um `float` é o `AVG` do banco.
fn escala_da_media(tabela: &Tabela, item: &Item) -> Result<Option<u32>, ErroDeBanco> {
    Ok(match item {
        Item::Agregado(Funcao::Media, Some(e)) => match tipo_da_expr(tabela, e)? {
            Some(TipoDb::Float) => None,
            Some(TipoDb::Decimal { casas }) => Some(casas),
            _ => Some(0),
        },
        _ => None,
    })
}

/// Os dígitos significativos da média escrita antes de virar `f64`: mais
/// que os 17 que um `f64` distingue.
const DIGITOS_DA_MEDIA: usize = 25;

/// A média exata a partir do texto "soma/contagem", no `f64` mais próximo.
///
/// A divisão não fica com o banco porque cada um a faz de um jeito: o
/// MySQL dá ao `AVG` de um DECIMAL ou BIGINT só 4 casas a mais
/// (`div_precision_increment`), e o `AVG` em DOUBLE soma com
/// arredondamento (41.40 / 3 sai 13.799999999999999). A soma de uma coluna
/// exata é exata nos três: dividida aqui, o mesmo dado dá o mesmo número
/// em qualquer banco. `escala` são as casas que o texto não traz (o
/// decimal do SQLite, que é o inteiro escalado). Sem linha, o banco manda
/// nulo.
fn media_do_texto(v: Valor, escala: u32) -> Result<Valor, ErroDeBanco> {
    let texto = match v {
        Valor::Nulo => return Ok(Valor::Nulo),
        Valor::Texto(t) => t,
        outro => {
            return Err(ErroDeBanco::Valor(format!(
                "a média veio do banco como {outro:?}, e não como soma/contagem."
            )));
        }
    };
    let erro = || ErroDeBanco::Valor(format!("a média veio do banco como '{texto}', e não como soma/contagem."));
    let (soma, contagem) = texto.split_once('/').ok_or_else(erro)?;
    let soma = titan_runtime::Decimal::de_texto(soma.trim()).map_err(|_| erro())?;
    let contagem: u128 = contagem.trim().parse().ok().filter(|c| *c > 0).ok_or_else(erro)?;
    let divisor = soma
        .casas()
        .checked_add(escala)
        .and_then(|casas| 10u128.checked_pow(casas))
        .and_then(|p| p.checked_mul(contagem))
        .ok_or_else(erro)?;
    let dividendo = soma.mantissa().unsigned_abs();
    let inteiro = dividendo / divisor;
    let mut resto = dividendo % divisor;
    let mut escrito = String::new();
    if soma.mantissa() < 0 {
        escrito.push('-');
    }
    escrito.push_str(&inteiro.to_string());
    escrito.push('.');
    let mut significativos = if inteiro > 0 { escrito.len() } else { 0 };
    let mut casas = 0;
    // `resto < divisor`, e o divisor cabe com folga num u128 (contagem até
    // 2^63 vezes 10^36): `resto * 10` não transborda.
    while resto != 0 && significativos < DIGITOS_DA_MEDIA && casas < 80 {
        resto = resto.checked_mul(10).ok_or_else(erro)?;
        let digito = resto / divisor;
        resto %= divisor;
        escrito.push(char::from(b'0' + digito as u8));
        casas += 1;
        if significativos > 0 || digito > 0 {
            significativos += 1;
        }
    }
    if casas == 0 {
        escrito.push('0');
    }
    escrito.parse::<f64>().map(Valor::Float).map_err(|_| erro())
}

fn coluna<'t>(tabela: &'t Tabela, nome: &str) -> Result<&'t crate::Coluna, ErroDeBanco> {
    tabela.coluna(nome).ok_or_else(|| {
        ErroDeBanco::Valor(format!(
            "a tabela '{}' não tem a coluna '{nome}'.",
            tabela.nome
        ))
    })
}

struct Escritor<'t> {
    dialeto: Dialeto,
    tabela: &'t Tabela,
    texto: String,
    parametros: Vec<Param>,
}

impl<'t> Escritor<'t> {
    fn novo(dialeto: Dialeto, tabela: &'t Tabela) -> Self {
        Escritor {
            dialeto,
            tabela,
            texto: String::new(),
            parametros: Vec::new(),
        }
    }

    fn fim(self) -> Sql {
        Sql {
            texto: self.texto,
            parametros: self.parametros,
        }
    }

    fn marcador(&mut self, p: Param) {
        self.parametros.push(p);
        self.texto
            .push_str(&self.dialeto.parametro(self.parametros.len()));
    }

    fn valor(&mut self, v: &Valor, tipo: TipoDb, onde: &str) -> Result<(), ErroDeBanco> {
        let p = para_param(v, tipo, self.dialeto == Dialeto::Sqlite, onde)?;
        self.marcador(p);
        Ok(())
    }

    fn valor_da_coluna(&mut self, nome: &str, v: &Valor) -> Result<(), ErroDeBanco> {
        let c = *coluna(self.tabela, nome)?;
        if matches!(v, Valor::Nulo) && !c.nulo {
            return Err(ErroDeBanco::Valor(format!(
                "a coluna '{nome}' de '{}' não aceita nil.",
                self.tabela.nome
            )));
        }
        self.valor(v, c.tipo, &format!("a coluna '{nome}'"))
    }

    fn filtro(&mut self, filtro: Option<&Expr>) -> Result<(), ErroDeBanco> {
        if let Some(f) = filtro {
            self.texto.push_str(" WHERE ");
            self.expr(f)?;
        }
        Ok(())
    }

    fn expr(&mut self, expr: &Expr) -> Result<(), ErroDeBanco> {
        match expr {
            Expr::Coluna(nome) => {
                coluna(self.tabela, nome)?;
                self.texto.push_str(&self.dialeto.cita(nome));
            }
            Expr::Valor(v) => {
                let tipo = tipo_do_valor(v).unwrap_or(TipoDb::Inteiro);
                self.valor(v, tipo, "o valor")?;
            }
            Expr::Compara(a, op, b) => self.compara(a, *op, b)?,
            Expr::E(partes) | Expr::Ou(partes) => {
                let (juncao, vazio) = if matches!(expr, Expr::E(_)) {
                    (" AND ", "1 = 1")
                } else {
                    (" OR ", "1 = 0")
                };
                if partes.is_empty() {
                    self.texto.push_str(vazio);
                    return Ok(());
                }
                self.texto.push('(');
                for (i, p) in partes.iter().enumerate() {
                    if i > 0 {
                        self.texto.push_str(juncao);
                    }
                    self.expr(p)?;
                }
                self.texto.push(')');
            }
            Expr::Nao(e) => {
                self.texto.push_str("NOT (");
                self.expr(e)?;
                self.texto.push(')');
            }
            Expr::Nulo(e) => {
                self.texto.push('(');
                self.expr(e)?;
                self.texto.push_str(" IS NULL)");
            }
            Expr::Contem(e, texto) | Expr::ComecaCom(e, texto) => {
                let prefixo = matches!(expr, Expr::ComecaCom(..));
                self.texto.push('(');
                self.expr(e)?;
                let padrao = padrao_de_texto(self.dialeto, texto, prefixo);
                if self.dialeto == Dialeto::Sqlite {
                    self.texto.push_str(" GLOB ");
                    self.marcador(Param::Texto(padrao));
                } else {
                    self.texto.push_str(" LIKE ");
                    self.marcador(Param::Texto(padrao));
                    self.texto.push_str(" ESCAPE '!'");
                }
                self.texto.push(')');
            }
            Expr::Procura(e, texto) => {
                let padrao = Param::Texto(padrao_de_busca(self.dialeto, texto));
                let (antes, meio, fim) = match self.dialeto {
                    Dialeto::Sqlite => ("(", " GLOB ", ")"),
                    Dialeto::Postgres => ("(", " ~ ", ")"),
                    // O 'c' é o de distinguir maiúsculas: as classes do
                    // padrão já dizem quais letras valem.
                    Dialeto::Mysql => ("REGEXP_LIKE(", ", ", ", 'c')"),
                };
                self.texto.push_str(antes);
                self.expr(e)?;
                self.texto.push_str(meio);
                self.marcador(padrao);
                self.texto.push_str(fim);
            }
            Expr::Em(e, valores) => {
                if valores.is_empty() {
                    self.texto.push_str("1 = 0");
                    return Ok(());
                }
                let tipo = self.tipo_ou(e, &valores[0])?;
                self.texto.push('(');
                self.expr(e)?;
                self.texto.push_str(" IN (");
                for (i, v) in valores.iter().enumerate() {
                    if i > 0 {
                        self.texto.push_str(", ");
                    }
                    self.valor(v, tipo, "um valor de `em`")?;
                }
                self.texto.push_str("))");
            }
            Expr::Entre(e, a, b) => {
                let tipo = self.tipo_ou(e, a)?;
                self.texto.push('(');
                self.expr(e)?;
                self.texto.push_str(" BETWEEN ");
                self.valor(a, tipo, "o início de `entre`")?;
                self.texto.push_str(" AND ");
                self.valor(b, tipo, "o fim de `entre`")?;
                self.texto.push(')');
            }
            Expr::Parte(parte, e) => {
                let data_hora = match tipo_da_expr(self.tabela, e)? {
                    Some(TipoDb::DataHora) => true,
                    Some(TipoDb::Data) => false,
                    _ => {
                        return Err(ErroDeBanco::Valor(format!(
                            "{parte:?} vale para coluna data ou data_hora."
                        )));
                    }
                };
                let mut dentro = Escritor::novo(self.dialeto, self.tabela);
                dentro.parametros = std::mem::take(&mut self.parametros);
                dentro.expr(e)?;
                self.parametros = dentro.parametros;
                let sql = self.dialeto.parte_da_data(*parte, &dentro.texto, data_hora);
                self.texto.push_str(&sql);
            }
        }
        Ok(())
    }

    /// O tipo do lado de cá, ou o do valor quando o lado de cá não tem.
    fn tipo_ou(&self, e: &Expr, v: &Valor) -> Result<TipoDb, ErroDeBanco> {
        Ok(tipo_da_expr(self.tabela, e)?
            .or_else(|| tipo_do_valor(v))
            .unwrap_or(TipoDb::Inteiro))
    }

    fn compara(&mut self, a: &Expr, op: Comparacao, b: &Expr) -> Result<(), ErroDeBanco> {
        // `coluna == nil` com o nil vindo de uma variável: `IS NULL`.
        let nulo = |e: &Expr| matches!(e, Expr::Valor(Valor::Nulo));
        if nulo(a) || nulo(b) {
            let outro = if nulo(a) { b } else { a };
            match op {
                Comparacao::Igual => return self.expr(&Expr::Nulo(Box::new(outro.clone()))),
                Comparacao::Diferente => {
                    return self.expr(&Expr::Nao(Box::new(Expr::Nulo(Box::new(outro.clone())))));
                }
                _ => {
                    return Err(ErroDeBanco::Valor(format!(
                        "`{}` não compara com nil.",
                        op.sql()
                    )));
                }
            }
        }
        let tipo = match (tipo_da_expr(self.tabela, a)?, tipo_da_expr(self.tabela, b)?) {
            (Some(t), _) if !matches!(a, Expr::Valor(_)) => t,
            (_, Some(t)) if !matches!(b, Expr::Valor(_)) => t,
            (Some(t), _) => t,
            (_, t) => t.unwrap_or(TipoDb::Inteiro),
        };
        self.texto.push('(');
        self.lado(a, tipo)?;
        self.texto.push(' ');
        self.texto.push_str(op.sql());
        self.texto.push(' ');
        self.lado(b, tipo)?;
        self.texto.push(')');
        Ok(())
    }

    /// Um lado de uma comparação: o valor solto vai no tipo do outro lado
    /// (o decimal nas casas da coluna, a data como o banco a guarda).
    fn lado(&mut self, e: &Expr, tipo: TipoDb) -> Result<(), ErroDeBanco> {
        match e {
            Expr::Valor(v) => {
                // No SQLite a coluna é o inteiro escalado, e o valor com mais
                // casas não teria como ir; nos outros, o banco compararia. O
                // erro é o mesmo nos três.
                if let (Valor::Decimal(d), TipoDb::Decimal { casas }) = (v, tipo)
                    && d.casas() > casas
                {
                    return Err(ErroDeBanco::Valor(format!(
                        "o valor {d} tem mais casas do que a coluna ({casas})."
                    )));
                }
                self.valor(v, tipo, "o valor comparado")
            }
            outro => self.expr(outro),
        }
    }

    fn item(&mut self, item: &Item) -> Result<(), ErroDeBanco> {
        let d = self.dialeto;
        match item {
            Item::Expr(e) => self.expr(e),
            Item::Agregado(Funcao::Contar, None) => {
                self.texto.push_str("COUNT(*)");
                Ok(())
            }
            Item::Agregado(f, Some(e)) => {
                let tipo = tipo_da_expr(self.tabela, e)?.unwrap_or(TipoDb::Inteiro);
                let x = self.sub_expr(e)?;
                let sql = match f {
                    Funcao::Contar => format!("COUNT({x})"),
                    Funcao::Minimo => format!("MIN({x})"),
                    Funcao::Maximo => format!("MAX({x})"),
                    Funcao::Soma => match (d, tipo) {
                        // O Postgres soma BIGINT em NUMERIC, e o MySQL em
                        // DECIMAL: volta ao inteiro.
                        (Dialeto::Postgres, TipoDb::Inteiro | TipoDb::Id) => {
                            format!("COALESCE(CAST(SUM({x}) AS BIGINT), 0)")
                        }
                        (Dialeto::Mysql, TipoDb::Inteiro | TipoDb::Id) => {
                            format!("COALESCE(CAST(SUM({x}) AS SIGNED), 0)")
                        }
                        (Dialeto::Mysql, TipoDb::Decimal { casas }) => {
                            format!("COALESCE(CAST(SUM({x}) AS DECIMAL(28, {casas})), 0)")
                        }
                        (_, TipoDb::Float) => format!("COALESCE(SUM({x}), 0.0)"),
                        _ => format!("COALESCE(SUM({x}), 0)"),
                    },
                    // A média de uma coluna exata vai como "soma/contagem",
                    // e a divisão é do `media_do_texto`; a de um `float`
                    // é o `AVG` do banco.
                    Funcao::Media => match (d, tipo) {
                        (Dialeto::Postgres, TipoDb::Float) => {
                            format!("CAST(AVG({x}) AS DOUBLE PRECISION)")
                        }
                        (Dialeto::Mysql | Dialeto::Sqlite, TipoDb::Float) => format!("AVG({x})"),
                        (_, TipoDb::Inteiro | TipoDb::Id | TipoDb::Decimal { .. }) => match d {
                            Dialeto::Postgres => {
                                format!("(CAST(SUM({x}) AS TEXT) || '/' || CAST(COUNT({x}) AS TEXT))")
                            }
                            Dialeto::Mysql => format!("CONCAT(SUM({x}), '/', COUNT({x}))"),
                            Dialeto::Sqlite => format!("(SUM({x}) || '/' || COUNT({x}))"),
                        },
                        (_, outro) => {
                            return Err(ErroDeBanco::Valor(format!(
                                "a média vale para colunas numéricas, e não para {outro:?}."
                            )));
                        }
                    },
                };
                self.texto.push_str(&sql);
                Ok(())
            }
            Item::Agregado(f, None) => {
                Err(ErroDeBanco::Valor(format!("{f:?} precisa de uma coluna.")))
            }
        }
    }

    /// Uma expressão escrita à parte, com os parâmetros na sequência.
    fn sub_expr(&mut self, e: &Expr) -> Result<String, ErroDeBanco> {
        let mut dentro = Escritor::novo(self.dialeto, self.tabela);
        dentro.parametros = std::mem::take(&mut self.parametros);
        dentro.expr(e)?;
        self.parametros = dentro.parametros;
        Ok(dentro.texto)
    }

    /// A média de uma coluna exata, para ordenar: numérica, e não o texto
    /// "soma/contagem" do item. No MySQL, em DECIMAL(65, 30), para que o
    /// `AVG` não pare em 4 casas a mais e empate o que não é igual.
    fn media_para_ordem(&mut self, item: &Item) -> Result<(), ErroDeBanco> {
        let Item::Agregado(Funcao::Media, Some(e)) = item else {
            return self.item(item);
        };
        let x = self.sub_expr(e)?;
        let sql = match self.dialeto {
            Dialeto::Mysql => format!("AVG(CAST({x} AS DECIMAL(65, 30)))"),
            Dialeto::Postgres | Dialeto::Sqlite => format!("AVG({x})"),
        };
        self.texto.push_str(&sql);
        Ok(())
    }

    fn ordem(&mut self, o: &Ordem, selecao: &Selecao) -> Result<(), ErroDeBanco> {
        let d = self.dialeto;
        let itens = match selecao {
            Selecao::Itens(itens) => &itens[..],
            _ => &[],
        };
        let nulo = match &o.alvo {
            Alvo::Coluna(nome) => {
                let c = coluna(self.tabela, nome)?;
                self.texto.push_str(&d.cita(nome));
                c.nulo
            }
            Alvo::Item(i) if *i < itens.len() => {
                if escala_da_media(self.tabela, &itens[*i])?.is_some() {
                    self.media_para_ordem(&itens[*i])?;
                } else {
                    self.texto.push_str(&d.cita(&format!("i{i}")));
                }
                true
            }
            Alvo::Item(i) => {
                return Err(ErroDeBanco::Valor(format!("não há item {i} para ordenar.")));
            }
            Alvo::Calculo(item) => {
                if escala_da_media(self.tabela, item)?.is_some() {
                    self.media_para_ordem(item)?;
                } else {
                    match itens.iter().position(|i| i == item) {
                        Some(i) => self.texto.push_str(&d.cita(&format!("i{i}"))),
                        None => self.item(item)?,
                    }
                }
                true
            }
        };
        self.texto
            .push_str(if o.decrescente { " DESC" } else { " ASC" });
        // O nulo vem antes na ordem crescente, como no MySQL e no SQLite; o
        // Postgres o põe depois, se não for dito.
        if nulo && d == Dialeto::Postgres {
            self.texto.push_str(if o.decrescente {
                " NULLS LAST"
            } else {
                " NULLS FIRST"
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Coluna;
    use titan_runtime::{Data, DataHora, Decimal};

    static GASTO: Tabela = Tabela {
        nome: "gasto",
        colunas: &[
            Coluna {
                nome: "id",
                tipo: TipoDb::Id,
                nulo: false,
            },
            Coluna {
                nome: "descricao",
                tipo: TipoDb::Texto { maximo: Some(200) },
                nulo: false,
            },
            Coluna {
                nome: "valor",
                tipo: TipoDb::Decimal { casas: 2 },
                nulo: false,
            },
            Coluna {
                nome: "dia",
                tipo: TipoDb::Data,
                nulo: false,
            },
            Coluna {
                nome: "pago",
                tipo: TipoDb::Booleano,
                nulo: false,
            },
            Coluna {
                nome: "categoria_id",
                tipo: TipoDb::Inteiro,
                nulo: true,
            },
            Coluna {
                nome: "criado_em",
                tipo: TipoDb::DataHora,
                nulo: false,
            },
        ],
    };

    fn col(n: &'static str) -> Box<Expr> {
        Box::new(Expr::Coluna(n))
    }

    fn val(v: Valor) -> Box<Expr> {
        Box::new(Expr::Valor(v))
    }

    fn dec(s: &str) -> Valor {
        Valor::Decimal(Decimal::de_texto(s).unwrap())
    }

    fn os_tres(sql: impl Fn(Dialeto) -> Result<Sql, ErroDeBanco>) -> [Sql; 3] {
        [Dialeto::Postgres, Dialeto::Mysql, Dialeto::Sqlite].map(|d| sql(d).unwrap())
    }

    #[test]
    fn select_com_filtro_ordem_e_pagina() {
        let mut c = Consulta::de(&GASTO);
        c.filtro = Some(Expr::E(vec![
            Expr::Compara(col("valor"), Comparacao::MaiorIgual, val(dec("10.5"))),
            Expr::Compara(
                col("dia"),
                Comparacao::Menor,
                val(Valor::Data(Data::nova(2027, 1, 1).unwrap())),
            ),
            Expr::Contem(col("descricao"), "50%_off".into()),
            Expr::Nao(Box::new(Expr::Nulo(col("categoria_id")))),
        ]));
        c.ordem = vec![
            Ordem {
                alvo: Alvo::Coluna("dia"),
                decrescente: true,
            },
            Ordem {
                alvo: Alvo::Coluna("categoria_id"),
                decrescente: false,
            },
        ];
        c.limite = Some(20);
        c.deslocamento = Some(40);
        let [pg, my, lite] = os_tres(|d| c.sql(d));
        assert_eq!(
            pg.texto,
            "SELECT \"id\", \"descricao\", \"valor\", \"dia\", \"pago\", \"categoria_id\", \"criado_em\" FROM \"gasto\" \
             WHERE ((\"valor\" >= $1) AND (\"dia\" < $2) AND (\"descricao\" LIKE $3 ESCAPE '!') AND NOT ((\"categoria_id\" IS NULL))) \
             ORDER BY \"dia\" DESC, \"categoria_id\" ASC NULLS FIRST LIMIT $4 OFFSET $5"
        );
        assert_eq!(
            pg.parametros,
            [
                Param::Decimal {
                    mantissa: 1050,
                    casas: 2
                },
                Param::Data(Data::nova(2027, 1, 1).unwrap()),
                Param::Texto("%50!%!_off%".into()),
                Param::Inteiro(20),
                Param::Inteiro(40),
            ]
        );
        assert_eq!(
            my.texto,
            "SELECT `id`, `descricao`, `valor`, `dia`, `pago`, `categoria_id`, `criado_em` FROM `gasto` \
             WHERE ((`valor` >= ?) AND (`dia` < ?) AND (`descricao` LIKE ? ESCAPE '!') AND NOT ((`categoria_id` IS NULL))) \
             ORDER BY `dia` DESC, `categoria_id` ASC LIMIT ? OFFSET ?"
        );
        assert!(
            lite.texto.contains("(\"descricao\" GLOB ?)"),
            "{}",
            lite.texto
        );
        assert_eq!(
            lite.parametros[..3],
            [
                Param::Inteiro(1050),
                Param::Texto("2027-01-01".into()),
                Param::Texto("*50%_off*".into())
            ]
        );
    }

    #[test]
    fn nil_vira_is_null_e_em_vazio_e_falso() {
        let mut c = Consulta::de(&GASTO);
        c.filtro = Some(Expr::Ou(vec![
            Expr::Compara(col("categoria_id"), Comparacao::Igual, val(Valor::Nulo)),
            Expr::Compara(col("categoria_id"), Comparacao::Diferente, val(Valor::Nulo)),
            Expr::Em(col("id"), vec![]),
            Expr::Em(col("id"), vec![Valor::Inteiro(1), Valor::Inteiro(2)]),
            Expr::Entre(col("valor"), dec("1"), dec("2.5")),
        ]));
        c.selecao = Selecao::Contar;
        c.limite = Some(3);
        let pg = c.sql(Dialeto::Postgres).unwrap();
        assert_eq!(
            pg.texto,
            "SELECT COUNT(*) FROM \"gasto\" WHERE ((\"categoria_id\" IS NULL) OR NOT ((\"categoria_id\" IS NULL)) \
             OR 1 = 0 OR (\"id\" IN ($1, $2)) OR (\"valor\" BETWEEN $3 AND $4))"
        );
        assert_eq!(
            pg.parametros[2],
            Param::Decimal {
                mantissa: 100,
                casas: 2
            }
        );
        c.selecao = Selecao::Existe;
        c.filtro = None;
        assert_eq!(
            c.sql(Dialeto::Mysql).unwrap().texto,
            "SELECT 1 FROM `gasto` LIMIT ?"
        );
    }

    #[test]
    fn agrupar_por_mes_com_soma_e_ordem_pelo_agregado() {
        let mut c = Consulta::de(&GASTO);
        c.grupos = vec![Expr::Parte(Parte::Mes, col("dia"))];
        c.selecao = Selecao::Itens(vec![
                Item::Expr(Expr::Parte(Parte::Mes, col("dia"))),
                Item::Agregado(Funcao::Soma, Some(Expr::Coluna("valor"))),
                Item::Agregado(Funcao::Contar, None),
                Item::Agregado(Funcao::Media, Some(Expr::Coluna("valor"))),
            ]);
        c.ordem = vec![Ordem {
            alvo: Alvo::Item(1),
            decrescente: true,
        }];
        let [pg, my, lite] = os_tres(|d| c.sql(d));
        assert_eq!(
            pg.texto,
            "SELECT CAST(EXTRACT(MONTH FROM \"dia\") AS BIGINT) AS \"i0\", COALESCE(SUM(\"valor\"), 0) AS \"i1\", \
             COUNT(*) AS \"i2\", (CAST(SUM(\"valor\") AS TEXT) || '/' || CAST(COUNT(\"valor\") AS TEXT)) AS \"i3\" \
             FROM \"gasto\" GROUP BY CAST(EXTRACT(MONTH FROM \"dia\") AS BIGINT) ORDER BY \"i1\" DESC NULLS LAST"
        );
        assert_eq!(
            my.texto,
            "SELECT CAST(MONTH(`dia`) AS SIGNED) AS `i0`, COALESCE(CAST(SUM(`valor`) AS DECIMAL(28, 2)), 0) AS `i1`, \
             COUNT(*) AS `i2`, CONCAT(SUM(`valor`), '/', COUNT(`valor`)) AS `i3` FROM `gasto` \
             GROUP BY CAST(MONTH(`dia`) AS SIGNED) ORDER BY `i1` DESC"
        );
        assert_eq!(
            lite.texto,
            "SELECT CAST(strftime('%m', \"dia\") AS INTEGER) AS \"i0\", COALESCE(SUM(\"valor\"), 0) AS \"i1\", \
             COUNT(*) AS \"i2\", (SUM(\"valor\") || '/' || COUNT(\"valor\")) AS \"i3\" FROM \"gasto\" \
             GROUP BY CAST(strftime('%m', \"dia\") AS INTEGER) ORDER BY \"i1\" DESC"
        );
        assert_eq!(
            c.tipos_da_linha().unwrap(),
            [
                TipoDb::Inteiro,
                TipoDb::Decimal { casas: 2 },
                TipoDb::Inteiro,
                TipoDb::Float
            ]
        );
    }

    #[test]
    fn partes_da_data_hora_em_utc() {
        let mut c = Consulta::de(&GASTO);
        c.filtro = Some(Expr::Compara(
            Box::new(Expr::Parte(Parte::DiaDaSemana, col("criado_em"))),
            Comparacao::Igual,
            val(Valor::Inteiro(1)),
        ));
        let [pg, my, lite] = os_tres(|d| c.sql(d));
        assert!(
            pg.texto.ends_with(
                "WHERE (CAST(EXTRACT(ISODOW FROM \"criado_em\" AT TIME ZONE 'UTC') AS BIGINT) = $1)"
            ),
            "{}",
            pg.texto
        );
        assert!(
            my.texto
                .ends_with("WHERE (CAST(WEEKDAY(`criado_em`) + 1 AS SIGNED) = ?)"),
            "{}",
            my.texto
        );
        assert!(
            lite.texto.ends_with(
                "WHERE (((CAST(strftime('%w', \"criado_em\" / 1000.0, 'unixepoch') AS INTEGER) + 6) % 7 + 1) = ?)"
            ),
            "{}",
            lite.texto
        );
    }

    #[test]
    fn insert_update_e_delete() {
        let ins = Insercao {
            tabela: &GASTO,
            valores: vec![
                ("descricao", Valor::Texto("Mercado".into())),
                ("valor", dec("32.9")),
                ("categoria_id", Valor::Nulo),
                (
                    "criado_em",
                    Valor::DataHora(DataHora::de_ms(1_796_996_700_000).unwrap()),
                ),
            ],
        };
        let [pg, my, lite] = os_tres(|d| ins.sql(d));
        assert_eq!(
            pg.texto,
            "INSERT INTO \"gasto\" (\"descricao\", \"valor\", \"categoria_id\", \"criado_em\") VALUES ($1, $2, $3, $4) RETURNING \"id\""
        );
        assert_eq!(
            my.texto,
            "INSERT INTO `gasto` (`descricao`, `valor`, `categoria_id`, `criado_em`) VALUES (?, ?, ?, ?)"
        );
        assert_eq!(pg.parametros[2], Param::Nulo(TipoDb::Inteiro));
        assert_eq!(lite.parametros[3], Param::Inteiro(1_796_996_700_000));
        let up = Atualizacao {
            tabela: &GASTO,
            valores: vec![("pago", Valor::Booleano(true))],
            filtro: Some(Expr::Compara(
                col("id"),
                Comparacao::Igual,
                val(Valor::Inteiro(7)),
            )),
        };
        assert_eq!(
            up.sql(Dialeto::Postgres).unwrap().texto,
            "UPDATE \"gasto\" SET \"pago\" = $1 WHERE (\"id\" = $2)"
        );
        let del = Exclusao {
            tabela: &GASTO,
            filtro: None,
        };
        assert_eq!(
            del.sql(Dialeto::Mysql).unwrap().texto,
            "DELETE FROM `gasto`"
        );
    }

    #[test]
    fn erros_de_valor() {
        let ins = |coluna, v| {
            Insercao {
                tabela: &GASTO,
                valores: vec![(coluna, v)],
            }
            .sql(Dialeto::Sqlite)
        };
        assert_eq!(
            ins("valor", dec("1.005")).unwrap_err().to_string(),
            "a coluna 'valor' tem 2 casas decimais, e 1.005 não cabe nelas."
        );
        assert_eq!(
            ins("descricao", Valor::Nulo).unwrap_err().to_string(),
            "a coluna 'descricao' de 'gasto' não aceita nil."
        );
        assert_eq!(
            ins("sumida", Valor::Inteiro(1)).unwrap_err().to_string(),
            "a tabela 'gasto' não tem a coluna 'sumida'."
        );
        assert_eq!(
            ins("dia", Valor::Inteiro(1)).unwrap_err().to_string(),
            "a coluna 'dia' é data, e o valor é integer."
        );
    }

    #[test]
    fn passos_encadeados_e_ordem_por_agregado() {
        let c = Consulta::de(&GASTO)
            .onde(Expr::Compara(col("pago"), Comparacao::Igual, val(Valor::Booleano(true))))
            .onde(Expr::Nulo(col("categoria_id")))
            .agrupar(vec![Expr::Coluna("categoria_id")])
            .ordenar(Alvo::Calculo(Item::Agregado(Funcao::Soma, Some(Expr::Coluna("valor")))), true)
            .ordenar(Alvo::Calculo(Item::Agregado(Funcao::Contar, None)), false)
            .pagina(3, 10);
        assert_eq!((c.limite, c.deslocamento), (Some(10), Some(20)));
        let mut c2 = c.clone();
        c2.selecao = Selecao::Itens(vec![
            Item::Expr(Expr::Coluna("categoria_id")),
            Item::Agregado(Funcao::Soma, Some(Expr::Coluna("valor"))),
        ]);
        // A soma é item: a ordem usa o nome; a contagem não é, e vai inteira.
        assert_eq!(
            c2.sql(Dialeto::Postgres).unwrap().texto,
            "SELECT \"categoria_id\" AS \"i0\", COALESCE(SUM(\"valor\"), 0) AS \"i1\" FROM \"gasto\" \
             WHERE ((\"pago\" = $1) AND (\"categoria_id\" IS NULL)) GROUP BY \"categoria_id\" \
             ORDER BY \"i1\" DESC NULLS LAST, COUNT(*) ASC NULLS FIRST LIMIT $2 OFFSET $3"
        );
        // A página abaixo de 1 é a 1; o limite negativo é 0.
        let c3 = Consulta::de(&GASTO).pagina(-2, 5);
        assert_eq!((c3.limite, c3.deslocamento), (Some(5), Some(0)));
        assert_eq!(Consulta::de(&GASTO).limite(-1).limite, Some(0));
    }

    #[test]
    fn consulta_agrupada_mal_montada() {
        let erro = |c: &Consulta| match c.sql(Dialeto::Sqlite) {
            Err(ErroDeBanco::Valor(m)) => m,
            outro => panic!("{outro:?}"),
        };
        let agrupada = Consulta::de(&GASTO).agrupar(vec![Expr::Coluna("categoria_id")]);
        assert_eq!(erro(&agrupada), "uma consulta agrupada termina em `selecionar`.");
        let mut c = agrupada.clone();
        c.selecao = Selecao::Itens(vec![Item::Expr(Expr::Coluna("dia"))]);
        assert_eq!(
            erro(&c),
            "numa consulta agrupada, cada campo de `selecionar` é um grupo ou uma agregação."
        );
        let mut c = agrupada.ordenar(Alvo::Coluna("dia"), false);
        c.selecao = Selecao::Itens(vec![Item::Agregado(Funcao::Contar, None)]);
        assert_eq!(
            erro(&c),
            "numa consulta agrupada, ordene por um grupo ou por uma agregação."
        );
        let mut c = Consulta::de(&GASTO);
        c.selecao = Selecao::Itens(vec![
            Item::Expr(Expr::Coluna("dia")),
            Item::Agregado(Funcao::Contar, None),
        ]);
        assert_eq!(
            erro(&c),
            "sem `agrupar`, `selecionar` leva só agregações ou só colunas."
        );
    }

    #[test]
    fn media_exata_e_dividida_fora_do_banco() {
        let f = |t: &str, escala| media_do_texto(Valor::Texto(t.into()), escala);
        assert_eq!(f("41.40/3", 0), Ok(Valor::Float(13.8)));
        assert_eq!(f("4140/3", 2), Ok(Valor::Float(13.8)));
        assert_eq!(f("1/3", 0), Ok(Valor::Float(1.0 / 3.0)));
        assert_eq!(f("35/3", 0), Ok(Valor::Float(35.0 / 3.0)));
        assert_eq!(f("-7/2", 0), Ok(Valor::Float(-3.5)));
        assert_eq!(f("6/2", 0), Ok(Valor::Float(3.0)));
        assert_eq!(f("0.00/4", 0), Ok(Valor::Float(0.0)));
        assert_eq!(f("1/30000000000", 0), Ok(Valor::Float(1.0 / 3e10)));
        assert_eq!(media_do_texto(Valor::Nulo, 2), Ok(Valor::Nulo));
        assert!(f("x/3", 0).is_err());
        assert!(f("5/0", 0).is_err());
        assert!(f("5", 0).is_err());
        assert!(media_do_texto(Valor::Float(1.0), 0).is_err());
    }

    #[test]
    fn ordem_pela_media_e_numerica_e_nao_o_texto() {
        let mut c = Consulta::de(&GASTO);
        c.grupos = vec![Expr::Coluna("categoria_id")];
        let media = Item::Agregado(Funcao::Media, Some(Expr::Coluna("valor")));
        c.selecao = Selecao::Itens(vec![Item::Expr(Expr::Coluna("categoria_id")), media.clone()]);
        c.ordem = vec![
            Ordem { alvo: Alvo::Calculo(media), decrescente: true },
            Ordem { alvo: Alvo::Item(1), decrescente: false },
        ];
        let [pg, my, lite] = os_tres(|d| c.sql(d));
        assert!(pg.texto.ends_with("ORDER BY AVG(\"valor\") DESC NULLS LAST, AVG(\"valor\") ASC NULLS FIRST"), "{}", pg.texto);
        assert!(
            my.texto.ends_with("ORDER BY AVG(CAST(`valor` AS DECIMAL(65, 30))) DESC, AVG(CAST(`valor` AS DECIMAL(65, 30))) ASC"),
            "{}",
            my.texto
        );
        assert!(lite.texto.ends_with("ORDER BY AVG(\"valor\") DESC, AVG(\"valor\") ASC"), "{}", lite.texto);
    }

}
