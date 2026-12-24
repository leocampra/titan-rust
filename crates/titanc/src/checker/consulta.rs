//! As consultas de um `modelo` (Titan Web, T150) e a DSL de colunas (D11).
//!
//! ```text
//! local c = Gasto.onde(valor > 10 and categoria_id ~= nil)   -- passos: não
//! c = c.ordenar_desc(dia).pagina(p, 20)                      -- tocam o banco
//! local lista = c.todos()                                    -- fim: vai ao banco
//! local totais: {PorMes} = Gasto.agrupar(tempo.mes(dia))
//!     .ordenar_desc(soma(valor))
//!     .selecionar({mes = tempo.mes(dia), total = soma(valor), vezes = contar()})
//! ```
//!
//! **A consulta é um valor** de tipo [`Type::Consulta`], que só vive numa
//! local e se encadeia com ponto. Os passos (`onde`, `ordenar`,
//! `ordenar_desc`, `limite`, `pagina`, `agrupar`) devolvem outra consulta e
//! não tocam o banco; os fins (`todos`, `primeiro`, `contar`, `existe`,
//! `soma`, `media`, `minimo`, `maximo`, `selecionar`) vão ao banco, e por
//! isso têm os efeitos `assincrono` e `falivel` (`efeitos.rs`).
//!
//! **A DSL de colunas.** Dentro de um passo, um nome de coluna do modelo é a
//! coluna; se uma variável tem o mesmo nome, é erro, pedindo para renomeá-la.
//! A coluna entra em comparações, `and`, `or`, `not`, `== nil`, `contem`,
//! `comeca_com`, `procura`, `em`, `entre`, `tempo.ano`/`mes`/`dia_da_semana` e, em
//! `ordenar` (agrupada) e `selecionar`, nas agregações. Qualquer outra
//! expressão Titan, sem coluna, é calculada antes e vai como parâmetro: o
//! programa nunca escreve SQL.
//!
//! **`selecionar`** monta um record declarado, que vem do contexto (o tipo da
//! local, o retorno da função): cada campo é um grupo do `agrupar`, ou uma
//! agregação, conferidos aqui.
//!
//! **O Active Record (T151)** entra pela mesma porta: o passo `com(rel)`, os
//! fins `buscar(id)`, `atualizar({...})` e `excluir()` (em massa) e
//! `Gasto.criar(dados)`, só no modelo. `p:salvar()` e `p:excluir()` estão em
//! `registro.rs`.
//!
//! **O agrupamento está no tipo** (`grupos`, em texto), para o `ordenar` e o
//! `selecionar` de uma consulta agrupada guardada numa local serem
//! conferidos. A ordem dada antes do `agrupar` só se confere no runtime
//! (`titan-db`).

use super::*;
use crate::ast::{Args, Exp, FieldName, Var};

/// Os passos: devolvem outra consulta.
pub const PASSOS: &[&str] = &["onde", "ordenar", "ordenar_desc", "limite", "pagina", "agrupar", "com"];
/// Os fins: vão ao banco.
pub const FINS: &[&str] = &[
    "todos",
    "primeiro",
    "contar",
    "existe",
    "soma",
    "media",
    "minimo",
    "maximo",
    "selecionar",
    "buscar",
    "atualizar",
    "excluir",
    "criar",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agregacao {
    /// Do tipo da coluna; 0 sem linhas.
    Soma,
    /// Sempre `float?`: `nil` sem linhas.
    Media,
    Minimo,
    Maximo,
    /// `contar()`, as linhas.
    Contar,
}

impl Agregacao {
    fn de(nome: &str) -> Option<Agregacao> {
        Some(match nome {
            "soma" => Agregacao::Soma,
            "media" => Agregacao::Media,
            "minimo" => Agregacao::Minimo,
            "maximo" => Agregacao::Maximo,
            "contar" => Agregacao::Contar,
            _ => return None,
        })
    }

    pub fn nome(self) -> &'static str {
        match self {
            Agregacao::Soma => "soma",
            Agregacao::Media => "media",
            Agregacao::Minimo => "minimo",
            Agregacao::Maximo => "maximo",
            Agregacao::Contar => "contar",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParteDaData {
    Ano,
    Mes,
    /// 1 (segunda) a 7 (domingo), como `tempo.dia_da_semana`.
    DiaDaSemana,
}

impl ParteDaData {
    pub fn nome(self) -> &'static str {
        match self {
            ParteDaData::Ano => "ano",
            ParteDaData::Mes => "mes",
            ParteDaData::DiaDaSemana => "dia_da_semana",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comparacao {
    Igual,
    Diferente,
    Menor,
    MenorIgual,
    Maior,
    MaiorIgual,
}

impl Comparacao {
    fn de(op: &str) -> Option<Comparacao> {
        Some(match op {
            "==" => Comparacao::Igual,
            "~=" => Comparacao::Diferente,
            "<" => Comparacao::Menor,
            "<=" => Comparacao::MenorIgual,
            ">" => Comparacao::Maior,
            ">=" => Comparacao::MaiorIgual,
            _ => return None,
        })
    }

    fn ordena(self) -> bool {
        !matches!(self, Comparacao::Igual | Comparacao::Diferente)
    }
}

/// Uma expressão da DSL de colunas, tipada.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpDeColuna {
    pub loc: Loc,
    pub ty: Type,
    pub kind: KindDeColuna,
}

#[derive(Debug, Clone, PartialEq)]
pub enum KindDeColuna {
    Coluna(String),
    /// Uma expressão Titan sem coluna: calculada antes, vai como parâmetro.
    Valor(TypedExp),
    Compara(Box<ExpDeColuna>, Comparacao, Box<ExpDeColuna>),
    E(Box<ExpDeColuna>, Box<ExpDeColuna>),
    Ou(Box<ExpDeColuna>, Box<ExpDeColuna>),
    Nao(Box<ExpDeColuna>),
    /// `x == nil` (ou `~=`, com `negado`), com o `nil` escrito.
    Nulo {
        exp: Box<ExpDeColuna>,
        negado: bool,
    },
    Contem(Box<ExpDeColuna>, TypedExp),
    ComecaCom(Box<ExpDeColuna>, TypedExp),
    /// `nome.procura(busca)` (T186): contém, sem maiúsculas nem acentos.
    Procura(Box<ExpDeColuna>, TypedExp),
    Em(Box<ExpDeColuna>, TypedExp),
    Entre(Box<ExpDeColuna>, TypedExp, TypedExp),
    Parte(ParteDaData, Box<ExpDeColuna>),
    Agregado(Agregacao, Option<Box<ExpDeColuna>>),
}

impl ExpDeColuna {
    /// As expressões Titan de dentro, na ordem: o que se calcula antes.
    pub fn valores(&self) -> Vec<&TypedExp> {
        let mut out = Vec::new();
        self.junta_valores(&mut out);
        out
    }

    fn junta_valores<'a>(&'a self, out: &mut Vec<&'a TypedExp>) {
        match &self.kind {
            KindDeColuna::Coluna(_) => {}
            KindDeColuna::Valor(v) => out.push(v),
            KindDeColuna::Compara(a, _, b) | KindDeColuna::E(a, b) | KindDeColuna::Ou(a, b) => {
                a.junta_valores(out);
                b.junta_valores(out);
            }
            KindDeColuna::Nao(e)
            | KindDeColuna::Nulo { exp: e, .. }
            | KindDeColuna::Parte(_, e)
            | KindDeColuna::Agregado(_, Some(e)) => e.junta_valores(out),
            KindDeColuna::Agregado(_, None) => {}
            KindDeColuna::Contem(e, v)
            | KindDeColuna::ComecaCom(e, v)
            | KindDeColuna::Procura(e, v)
            | KindDeColuna::Em(e, v) => {
                e.junta_valores(out);
                out.push(v);
            }
            KindDeColuna::Entre(e, a, b) => {
                e.junta_valores(out);
                out.push(a);
                out.push(b);
            }
        }
    }

    /// O texto de uma coluna ou parte de data, como o programa o escreve:
    /// é o que identifica um grupo.
    pub fn texto_de_grupo(&self) -> Option<String> {
        match &self.kind {
            KindDeColuna::Coluna(c) => Some(c.clone()),
            KindDeColuna::Parte(p, e) => Some(format!("tempo.{}({})", p.nome(), e.texto_de_grupo()?)),
            _ => None,
        }
    }

    /// O texto, para as mensagens: grupo, agregação ou `a expressão`.
    fn descricao(&self) -> String {
        match &self.kind {
            KindDeColuna::Agregado(f, None) => format!("{}()", f.nome()),
            KindDeColuna::Agregado(f, Some(e)) => format!("{}({})", f.nome(), e.descricao()),
            _ => self.texto_de_grupo().unwrap_or_else(|| "a expressão".to_string()),
        }
    }
}

/// Um passo da consulta: devolve outra consulta, sem tocar o banco.
#[derive(Debug, Clone, PartialEq)]
pub enum PassoDeConsulta {
    Onde(ExpDeColuna),
    /// Cada alvo é uma coluna, uma parte de data ou (agrupada) uma
    /// agregação.
    Ordenar {
        alvos: Vec<ExpDeColuna>,
        decrescente: bool,
    },
    Limite(TypedExp),
    /// O número da página (a partir de 1) e o tamanho.
    Pagina(TypedExp, TypedExp),
    Agrupar(Vec<ExpDeColuna>),
    /// `com(categoria, itens)` (T151): as relações carregadas junto.
    Com(Vec<String>),
}

impl PassoDeConsulta {
    pub fn valores(&self) -> Vec<&TypedExp> {
        match self {
            PassoDeConsulta::Onde(e) => e.valores(),
            PassoDeConsulta::Ordenar { alvos: es, .. } | PassoDeConsulta::Agrupar(es) => {
                es.iter().flat_map(|e| e.valores()).collect()
            }
            PassoDeConsulta::Limite(n) => vec![n],
            PassoDeConsulta::Pagina(n, t) => vec![n, t],
            PassoDeConsulta::Com(_) => Vec::new(),
        }
    }
}

/// O fim da consulta: vai ao banco.
#[derive(Debug, Clone, PartialEq)]
pub enum FimDeConsulta {
    /// `{M}`.
    Todos,
    /// `M?`.
    Primeiro,
    /// `integer`, sem olhar `limite` nem `pagina`.
    Contar,
    Existe,
    /// `soma(valor)`, `media(...)`, `minimo(...)`, `maximo(...)`: a coluna
    /// (ou parte de data) e o tipo do resultado no `ty` do nó.
    Agregado(Agregacao, Box<ExpDeColuna>),
    /// Os campos na ordem em que o record os declara.
    Selecionar {
        record: String,
        campos: Vec<(String, ExpDeColuna)>,
    },
    /// `buscar(id)` (T151): `M?`.
    Buscar(TypedExp),
    /// `atualizar({campo = valor})`, em massa: as linhas mudadas. Os campos
    /// na ordem escrita, com os valores do programa e as regras do campo,
    /// que o código gerado confere antes de gravar.
    Atualizar(Vec<(String, TypedExp, Vec<crate::ast::Regra>)>),
    /// `excluir()`, em massa: as linhas excluídas.
    ExcluirTodos,
    /// `Gasto.criar(dados)`: o literal do modelo (montado do record, quando
    /// os dados vêm num).
    Criar(TypedExp),
}

impl FimDeConsulta {
    /// O fim muda o banco (T152): `criar` e as operações em massa.
    pub fn escreve(&self) -> bool {
        matches!(
            self,
            FimDeConsulta::Atualizar(_) | FimDeConsulta::ExcluirTodos | FimDeConsulta::Criar(_)
        )
    }

    pub fn valores(&self) -> Vec<&TypedExp> {
        match self {
            FimDeConsulta::Agregado(_, e) => e.valores(),
            FimDeConsulta::Selecionar { campos, .. } => {
                campos.iter().flat_map(|(_, e)| e.valores()).collect()
            }
            FimDeConsulta::Buscar(id) => vec![id],
            FimDeConsulta::Atualizar(campos) => campos.iter().map(|(_, v, _)| v).collect(),
            FimDeConsulta::Criar(dados) => vec![dados],
            _ => Vec::new(),
        }
    }
}

/// O que vale na DSL onde ela está sendo lida.
struct Dsl {
    modelo: String,
    meta: MetaModelo,
    campos: Vec<(String, Type)>,
    /// O passo ou fim, para as mensagens (`onde`, `selecionar`...).
    onde: &'static str,
    agregados: bool,
}

impl Dsl {
    fn coluna(&self, nome: &str) -> Option<&Type> {
        self.meta.coluna(nome)?;
        self.campos.iter().find(|(n, _)| n == nome).map(|(_, t)| t)
    }

    fn relacao(&self, nome: &str) -> Option<&RelacaoDeModelo> {
        self.meta.relacoes.iter().find(|r| r.campo() == nome)
    }
}

fn sem_opcional(ty: &Type) -> &Type {
    match ty {
        Type::Option { base } => base,
        outro => outro,
    }
}

fn opcional(ty: Type) -> Type {
    match ty {
        Type::Option { .. } => ty,
        outro => Type::Option {
            base: Box::new(outro),
        },
    }
}

fn numerico(ty: &Type) -> bool {
    matches!(ty, Type::Integer | Type::Float | Type::Decimal)
}

fn ordenavel(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Integer | Type::Float | Type::Decimal | Type::String | Type::Data | Type::DataHora
    )
}

pub(super) fn lista(nomes: &[&str]) -> String {
    nomes.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")
}

impl Checker {
    /// `Produto.x(...)` ou `consulta.x(...)` em que `x` é operação de
    /// consulta. `None` quando não é consulta: a chamada segue o caminho
    /// comum.
    pub(super) fn talvez_consulta(
        &mut self,
        loc: &Loc,
        callee: &Exp,
        args: &Args,
        context: Option<&Type>,
    ) -> Option<Option<(TypedExp, Vec<Type>)>> {
        let e_operacao = |nome: &str| PASSOS.contains(&nome) || FINS.contains(&nome);
        match args {
            Args::ArgsMethod { method, .. }
                if e_operacao(method)
                    && (self.modelo_base(callee).is_some() || self.e_consulta(callee)) =>
            {
                self.error(
                    *loc,
                    format!(
                        "a consulta se encadeia com ponto: escreva '.{method}(...)', e não ':{method}(...)'."
                    ),
                );
                Some(None)
            }
            Args::ArgsFunc { args, .. } => {
                let Exp::ExpVar { var, .. } = callee else {
                    return None;
                };
                let Var::VarDot { exp: base, name, .. } = var.as_ref() else {
                    return None;
                };
                let base = if let Some(modelo) = self.modelo_base(base) {
                    if !e_operacao(name) {
                        return None;
                    }
                    TypedExp {
                        loc: exp_loc(base),
                        ty: Type::Consulta {
                            modelo: modelo.clone(),
                            grupos: Vec::new(),
                        },
                        kind: TypedExpKind::ConsultaDe { modelo },
                    }
                } else if self.e_consulta(base) {
                    let base = self.check_exp(base, None);
                    if !e_operacao(name) {
                        self.error(
                            *loc,
                            format!(
                                "'{name}' não é operação de consulta. Os passos são {}; os fins, {}.",
                                lista(PASSOS),
                                lista(FINS)
                            ),
                        );
                        return Some(None);
                    }
                    match base {
                        Some(b) => b,
                        None => return Some(None),
                    }
                } else {
                    return None;
                };
                Some(
                    self.operacao_de_consulta(*loc, base, name, args, context)
                        .map(|t| {
                            let ty = t.ty.clone();
                            (t, vec![ty])
                        }),
                )
            }
            Args::ArgsMethod { .. } => None,
        }
    }

    /// `Produto` ou `modelos.Produto`, quando é um modelo.
    fn modelo_base(&self, exp: &Exp) -> Option<String> {
        let r = self.base_de_record(exp)?;
        self.modelo_do_record(&r).map(|_| r)
    }

    /// Sem tipar: a expressão é uma consulta (uma local de consulta, ou um
    /// passo sobre um modelo ou sobre outra consulta). São as únicas formas
    /// de ter uma: nenhuma função a devolve e nenhum record a guarda.
    fn e_consulta(&self, exp: &Exp) -> bool {
        match exp {
            Exp::ExpVar { var, .. } => match var.as_ref() {
                Var::VarName { name, .. } => matches!(
                    self.st.find_symbol(name),
                    Some(Symbol {
                        ty: Type::Consulta { .. },
                        ..
                    })
                ),
                _ => false,
            },
            Exp::ExpCall {
                exp,
                args: Args::ArgsFunc { .. },
                ..
            } => match exp.as_ref() {
                Exp::ExpVar { var, .. } => match var.as_ref() {
                    Var::VarDot { exp: b, name, .. } => {
                        PASSOS.contains(&name.as_str())
                            && (self.modelo_base(b).is_some() || self.e_consulta(b))
                    }
                    _ => false,
                },
                _ => false,
            },
            _ => false,
        }
    }

    fn aridade(&mut self, loc: Loc, nome: &str, esperado: usize, args: &[Exp]) -> bool {
        if args.len() == esperado {
            return true;
        }
        self.error(
            loc,
            format!(
                "'{nome}' espera {esperado} argumento(s), mas recebeu {}.",
                args.len()
            ),
        );
        false
    }

    fn inteiro_de(&mut self, exp: &Exp, nome: &str) -> Option<TypedExp> {
        let t = self.check_exp(exp, Some(&Type::Integer))?;
        if !t.ty.equals(&Type::Integer) {
            self.error(
                t.loc,
                format!("'{nome}' recebe integer, e o valor é {}.", type_name(&t.ty)),
            );
            return None;
        }
        Some(t)
    }

    fn operacao_de_consulta(
        &mut self,
        loc: Loc,
        base: TypedExp,
        nome: &str,
        args: &[Exp],
        context: Option<&Type>,
    ) -> Option<TypedExp> {
        let Type::Consulta { modelo, grupos } = base.ty.clone() else {
            unreachable!("a base de uma operação de consulta é uma consulta")
        };
        let meta = self.modelo_do_record(&modelo)?.clone();
        let tipo_do_modelo = self.tipo_nominal_completo(&modelo)?;
        let campos = self.campos_do_record(&modelo, &[]);
        let agrupada = !grupos.is_empty();
        let dsl = |onde, agregados| Dsl {
            modelo: modelo.clone(),
            meta: meta.clone(),
            campos: campos.clone(),
            onde,
            agregados,
        };
        let base = Box::new(base);
        let passo = |passo, grupos| TypedExp {
            loc,
            ty: Type::Consulta {
                modelo: modelo.clone(),
                grupos,
            },
            kind: TypedExpKind::PassoDeConsulta {
                base: base.clone(),
                passo: Box::new(passo),
            },
        };
        let fim = |fim, ty| TypedExp {
            loc,
            ty,
            kind: TypedExpKind::FimDeConsulta {
                base: base.clone(),
                fim: Box::new(fim),
            },
        };
        let sem_grupos = |this: &mut Checker| {
            if agrupada {
                this.error(
                    loc,
                    format!(
                        "a consulta está agrupada ({}) e termina em `selecionar`, e não em `{nome}`.",
                        grupos.join(", ")
                    ),
                );
                return false;
            }
            true
        };
        match nome {
            "onde" => {
                if !self.aridade(loc, nome, 1, args) {
                    return None;
                }
                let c = self.coluna_exp(&args[0], &dsl("onde", false), Some(&Type::Boolean))?;
                if !c.ty.equals(&Type::Boolean) {
                    self.error(
                        c.loc,
                        format!(
                            "o `onde` precisa de uma condição (boolean), e esta é {}.",
                            type_name(&c.ty)
                        ),
                    );
                    return None;
                }
                Some(passo(PassoDeConsulta::Onde(c), grupos))
            }
            "ordenar" | "ordenar_desc" => {
                if args.is_empty() {
                    self.error(loc, format!("'{nome}' precisa de ao menos uma coluna."));
                    return None;
                }
                let mut alvos = Vec::new();
                for a in args {
                    let c = self.coluna_exp(a, &dsl("ordenar", agrupada), None)?;
                    match &c.kind {
                        KindDeColuna::Coluna(_) | KindDeColuna::Parte(..) => {
                            let texto = c.texto_de_grupo().unwrap_or_default();
                            if agrupada && !grupos.contains(&texto) {
                                self.error(
                                    c.loc,
                                    format!(
                                        "a consulta está agrupada por {}: ordene por um grupo ou por uma agregação, e não por '{texto}'.",
                                        grupos.join(", ")
                                    ),
                                );
                                return None;
                            }
                        }
                        KindDeColuna::Agregado(..) => {}
                        _ => {
                            self.error(
                                c.loc,
                                format!(
                                    "'{nome}' recebe uma coluna, uma parte de data (`tempo.mes(dia)`) ou, numa consulta agrupada, uma agregação."
                                ),
                            );
                            return None;
                        }
                    }
                    alvos.push(c);
                }
                Some(passo(
                    PassoDeConsulta::Ordenar {
                        alvos,
                        decrescente: nome == "ordenar_desc",
                    },
                    grupos,
                ))
            }
            "limite" => {
                if !self.aridade(loc, nome, 1, args) {
                    return None;
                }
                let n = self.inteiro_de(&args[0], nome)?;
                Some(passo(PassoDeConsulta::Limite(n), grupos))
            }
            "pagina" => {
                if !self.aridade(loc, nome, 2, args) {
                    return None;
                }
                let n = self.inteiro_de(&args[0], nome)?;
                let t = self.inteiro_de(&args[1], nome)?;
                Some(passo(PassoDeConsulta::Pagina(n, t), grupos))
            }
            "agrupar" => {
                if args.is_empty() {
                    self.error(loc, "'agrupar' precisa de ao menos uma coluna.");
                    return None;
                }
                let mut es = Vec::new();
                let mut novos = grupos.clone();
                for a in args {
                    let c = self.coluna_exp(a, &dsl("agrupar", false), None)?;
                    let Some(texto) = c.texto_de_grupo() else {
                        self.error(
                            c.loc,
                            "'agrupar' recebe colunas e partes de data (`tempo.mes(dia)`).",
                        );
                        return None;
                    };
                    if novos.contains(&texto) {
                        self.error(c.loc, format!("a consulta já está agrupada por '{texto}'."));
                        return None;
                    }
                    novos.push(texto);
                    es.push(c);
                }
                Some(passo(PassoDeConsulta::Agrupar(es), novos))
            }
            "todos" | "primeiro" | "contar" | "existe" => {
                if !self.aridade(loc, nome, 0, args) || !sem_grupos(self) {
                    return None;
                }
                let (f, ty) = match nome {
                    "todos" => (
                        FimDeConsulta::Todos,
                        Type::Array {
                            elem: Box::new(tipo_do_modelo),
                        },
                    ),
                    "primeiro" => (FimDeConsulta::Primeiro, opcional(tipo_do_modelo)),
                    "contar" => (FimDeConsulta::Contar, Type::Integer),
                    _ => (FimDeConsulta::Existe, Type::Boolean),
                };
                Some(fim(f, ty))
            }
            "soma" | "media" | "minimo" | "maximo" => {
                if !self.aridade(loc, nome, 1, args) || !sem_grupos(self) {
                    return None;
                }
                let f = Agregacao::de(nome).expect("nome conferido no braço");
                let c = self.coluna_exp(&args[0], &dsl(f.nome(), false), None)?;
                let (c, ty) = self.alvo_de_agregacao(f, c)?;
                Some(fim(FimDeConsulta::Agregado(f, Box::new(c)), ty))
            }
            "selecionar" => {
                if !self.aridade(loc, nome, 1, args) {
                    return None;
                }
                let (record, campos, ty) =
                    self.selecionar(loc, &args[0], &dsl("selecionar", true), &grupos, context)?;
                Some(fim(FimDeConsulta::Selecionar { record, campos }, ty))
            }
            "com" => {
                if agrupada {
                    self.error(
                        loc,
                        "`com` carrega as relações de registros inteiros, e a consulta está agrupada.",
                    );
                    return None;
                }
                let rels = self.relacoes_do_com(loc, &meta, args)?;
                Some(passo(PassoDeConsulta::Com(rels), grupos))
            }
            "buscar" => {
                if !self.aridade(loc, nome, 1, args) || !sem_grupos(self) {
                    return None;
                }
                let id = self.inteiro_de(&args[0], nome)?;
                Some(fim(FimDeConsulta::Buscar(id), opcional(tipo_do_modelo)))
            }
            "excluir" => {
                if !self.aridade(loc, nome, 0, args) || !sem_grupos(self) {
                    return None;
                }
                Some(fim(FimDeConsulta::ExcluirTodos, Type::Integer))
            }
            "atualizar" => {
                if !self.aridade(loc, nome, 1, args) || !sem_grupos(self) {
                    return None;
                }
                let campos = self.campos_do_atualizar(&args[0], &meta, &campos)?;
                Some(fim(FimDeConsulta::Atualizar(campos), Type::Integer))
            }
            "criar" => {
                if !matches!(base.kind, TypedExpKind::ConsultaDe { .. }) {
                    self.error(
                        loc,
                        format!("`criar` vale no modelo (`{modelo}.criar(...)`), e não numa consulta."),
                    );
                    return None;
                }
                if !self.aridade(loc, nome, 1, args) {
                    return None;
                }
                let dados = self.dados_do_criar(&args[0], &modelo, &meta, &tipo_do_modelo)?;
                Some(fim(FimDeConsulta::Criar(dados), tipo_do_modelo))
            }
            _ => unreachable!("operação conferida em `talvez_consulta`"),
        }
    }

    /// A coluna (ou parte de data) de uma agregação e o tipo que ela dá.
    fn alvo_de_agregacao(&mut self, f: Agregacao, c: ExpDeColuna) -> Option<(ExpDeColuna, Type)> {
        if !matches!(c.kind, KindDeColuna::Coluna(_) | KindDeColuna::Parte(..)) {
            self.error(
                c.loc,
                format!(
                    "'{}' recebe uma coluna ou uma parte de data (`tempo.mes(dia)`).",
                    f.nome()
                ),
            );
            return None;
        }
        let base = sem_opcional(&c.ty).clone();
        let ok = match f {
            Agregacao::Soma | Agregacao::Media => numerico(&base),
            _ => ordenavel(&base),
        };
        if !ok {
            let o_que = if matches!(f, Agregacao::Soma | Agregacao::Media) {
                "colunas numéricas (integer, float, decimal)"
            } else {
                "colunas que se ordenam (números, string, data, data_hora)"
            };
            self.error(
                c.loc,
                format!(
                    "'{}' vale para {o_que}, e '{}' é {}.",
                    f.nome(),
                    c.descricao(),
                    type_name(&c.ty)
                ),
            );
            return None;
        }
        let ty = match f {
            Agregacao::Soma => base,
            Agregacao::Media => opcional(Type::Float),
            Agregacao::Minimo | Agregacao::Maximo => opcional(base),
            Agregacao::Contar => Type::Integer,
        };
        Some((c, ty))
    }

    /// `selecionar({campo = ..., ...})` para o record do contexto.
    #[allow(clippy::type_complexity)]
    fn selecionar(
        &mut self,
        loc: Loc,
        arg: &Exp,
        dsl: &Dsl,
        grupos: &[String],
        context: Option<&Type>,
    ) -> Option<(String, Vec<(String, ExpDeColuna)>, Type)> {
        let record = match context {
            Some(Type::Array { elem }) => match elem.as_ref() {
                Type::Record { name, .. } => Some(name.clone()),
                _ => None,
            },
            _ => None,
        };
        let Some(record) = record else {
            self.error(
                loc,
                "`selecionar` monta um record declarado, e daqui não se vê qual: declare o tipo da \
                 local (`local linhas: {Total} = ...`) ou use a consulta no `return` de uma \
                 função que o diz.",
            );
            return None;
        };
        if self.modelo_do_record(&record).is_some() {
            self.error(
                loc,
                format!(
                    "`selecionar` monta um record declarado com o que a consulta calcula, e \
                     '{record}' é um modelo: os registros inteiros vêm de `todos()`."
                ),
            );
            return None;
        }
        let Exp::ExpInitList { fields, .. } = arg else {
            self.error(
                exp_loc(arg),
                format!(
                    "`selecionar` recebe o literal de '{record}': `{{campo = coluna ou agregação, ...}}`."
                ),
            );
            return None;
        };
        let tipo_do_record = self.tipo_nominal_completo(&record)?;
        let declarados = self.campos_do_record(&record, &[]);
        let mut achados: Vec<(String, ExpDeColuna)> = Vec::new();
        let mut ok = true;
        for field in fields {
            let FieldName::Name(nome) = &field.name else {
                self.error(
                    field.loc,
                    format!("cada campo de `selecionar` tem nome: `{{campo = ...}}` de '{record}'."),
                );
                ok = false;
                continue;
            };
            let Some((_, tipo)) = declarados.iter().find(|(n, _)| n == nome) else {
                self.error(field.loc, format!("'{record}' não tem o campo '{nome}'."));
                ok = false;
                continue;
            };
            if achados.iter().any(|(n, _)| n == nome) {
                self.error(field.loc, format!("o campo '{nome}' aparece duas vezes."));
                ok = false;
                continue;
            }
            let Some(c) = self.coluna_exp(&field.exp, dsl, Some(tipo)) else {
                ok = false;
                continue;
            };
            match &c.kind {
                KindDeColuna::Coluna(_) | KindDeColuna::Parte(..) => {
                    let texto = c.texto_de_grupo().unwrap_or_default();
                    if !grupos.is_empty() && !grupos.contains(&texto) {
                        self.error(
                            c.loc,
                            format!(
                                "o campo '{nome}' é '{texto}', que não está no `agrupar` ({}): use uma agregação ou agrupe por ele.",
                                grupos.join(", ")
                            ),
                        );
                        ok = false;
                        continue;
                    }
                }
                KindDeColuna::Agregado(..) => {}
                _ => {
                    self.error(
                        c.loc,
                        format!(
                            "o campo '{nome}' de `selecionar` é uma coluna, uma parte de data ou uma agregação; um valor do programa ou uma condição não entra aqui."
                        ),
                    );
                    ok = false;
                    continue;
                }
            }
            let cabe = tipo.equals(&c.ty)
                || matches!(tipo, Type::Option { base } if base.equals(sem_opcional(&c.ty)));
            if !cabe {
                let dica = if matches!(tipo, Type::Option { .. }) {
                    String::new()
                } else if matches!(c.ty, Type::Option { .. }) {
                    format!(" (declare '{nome}: {}')", type_name(&c.ty))
                } else {
                    String::new()
                };
                self.error(
                    c.loc,
                    format!(
                        "o campo '{nome}' de '{record}' é {}, e '{}' dá {}{dica}.",
                        type_name(tipo),
                        c.descricao(),
                        type_name(&c.ty)
                    ),
                );
                ok = false;
                continue;
            }
            achados.push((nome.clone(), c));
        }
        if !ok {
            return None;
        }
        let faltam: Vec<&str> = declarados
            .iter()
            .filter(|(n, _)| !achados.iter().any(|(a, _)| a == n))
            .map(|(n, _)| n.as_str())
            .collect();
        if !faltam.is_empty() {
            self.error(
                exp_loc(arg),
                format!(
                    "faltam campos de '{record}' no `selecionar`: {}.",
                    faltam.join(", ")
                ),
            );
            return None;
        }
        if grupos.is_empty() {
            let agregados = achados
                .iter()
                .filter(|(_, c)| matches!(c.kind, KindDeColuna::Agregado(..)))
                .count();
            if agregados != 0 && agregados != achados.len() {
                self.error(
                    exp_loc(arg),
                    "sem `agrupar`, `selecionar` leva só agregações (uma linha com os totais) ou \
                     só colunas (uma linha por registro).",
                );
                return None;
            }
        }
        let campos = declarados
            .iter()
            .filter_map(|(n, _)| achados.iter().position(|(a, _)| a == n))
            .map(|i| achados[i].clone())
            .collect();
        Some((
            record,
            campos,
            Type::Array {
                elem: Box::new(tipo_do_record),
            },
        ))
    }

    /// A expressão cita uma coluna (ou relação) do modelo: é da DSL.
    fn cita_coluna(&self, exp: &Exp, dsl: &Dsl) -> bool {
        let c = |e: &Exp| self.cita_coluna(e, dsl);
        match exp {
            Exp::ExpVar { var, .. } => match var.as_ref() {
                Var::VarName { name, .. } => dsl.coluna(name).is_some() || dsl.relacao(name).is_some(),
                Var::VarDot { exp, .. } => c(exp),
                Var::VarBracket { exp1, exp2, .. } => c(exp1) || c(exp2),
            },
            Exp::ExpCall { exp, args, .. } => {
                c(exp)
                    || match args {
                        Args::ArgsFunc { args, .. } | Args::ArgsMethod { args, .. } => {
                            args.iter().any(c)
                        }
                    }
            }
            Exp::ExpBinop { lhs, rhs, .. } => c(lhs) || c(rhs),
            Exp::ExpUnop { exp, .. }
            | Exp::ExpCast { exp, .. }
            | Exp::ExpAdjust { exp, .. }
            | Exp::ExpExtra { exp, .. } => c(exp),
            Exp::ExpConcat { exps, .. } => exps.iter().any(c),
            Exp::ExpInitList { fields, .. } => fields.iter().any(|f| c(&f.exp)),
            Exp::ExpMatch { exp, arms, .. } => c(exp) || arms.iter().any(|a| c(&a.body)),
            Exp::ExpNil { .. }
            | Exp::ExpBool { .. }
            | Exp::ExpInteger { .. }
            | Exp::ExpFloat { .. }
            | Exp::ExpString { .. } => false,
        }
    }

    /// `soma(...)`, `contar()`...: uma agregação, que é da DSL mesmo sem
    /// coluna.
    fn chama_agregacao(exp: &Exp) -> Option<(Agregacao, &[Exp])> {
        let Exp::ExpCall {
            exp,
            args: Args::ArgsFunc { args, .. },
            ..
        } = exp
        else {
            return None;
        };
        let Exp::ExpVar { var, .. } = exp.as_ref() else {
            return None;
        };
        let Var::VarName { name, .. } = var.as_ref() else {
            return None;
        };
        Agregacao::de(name).map(|f| (f, args.as_slice()))
    }

    /// O nome de uma coluna citada, para as mensagens.
    fn coluna_citada(&self, exp: &Exp, dsl: &Dsl) -> String {
        let mut achada = None;
        self.acha_coluna(exp, dsl, &mut achada);
        achada.unwrap_or_default()
    }

    fn acha_coluna(&self, exp: &Exp, dsl: &Dsl, out: &mut Option<String>) {
        if out.is_some() {
            return;
        }
        if let Exp::ExpVar { var, .. } = exp
            && let Var::VarName { name, .. } = var.as_ref()
            && (dsl.coluna(name).is_some() || dsl.relacao(name).is_some())
        {
            *out = Some(name.clone());
            return;
        }
        match exp {
            Exp::ExpVar { var, .. } => match var.as_ref() {
                Var::VarDot { exp, .. } => self.acha_coluna(exp, dsl, out),
                Var::VarBracket { exp1, exp2, .. } => {
                    self.acha_coluna(exp1, dsl, out);
                    self.acha_coluna(exp2, dsl, out);
                }
                Var::VarName { .. } => {}
            },
            Exp::ExpCall { exp, args, .. } => {
                self.acha_coluna(exp, dsl, out);
                let (Args::ArgsFunc { args, .. } | Args::ArgsMethod { args, .. }) = args;
                for a in args {
                    self.acha_coluna(a, dsl, out);
                }
            }
            Exp::ExpBinop { lhs, rhs, .. } => {
                self.acha_coluna(lhs, dsl, out);
                self.acha_coluna(rhs, dsl, out);
            }
            Exp::ExpUnop { exp, .. } | Exp::ExpCast { exp, .. } => self.acha_coluna(exp, dsl, out),
            Exp::ExpConcat { exps, .. } => {
                for e in exps {
                    self.acha_coluna(e, dsl, out);
                }
            }
            _ => {}
        }
    }

    /// Um valor do programa num lugar da DSL (o outro lado de uma
    /// comparação, o argumento de `contem`...): sem coluna dentro.
    fn valor_da_dsl(&mut self, exp: &Exp, dsl: &Dsl, esperado: Option<&Type>, o_que: &str) -> Option<TypedExp> {
        if self.cita_coluna(exp, dsl) {
            self.error(
                exp_loc(exp),
                format!(
                    "{o_que} é um valor do programa, e esta expressão usa a coluna '{}'.",
                    self.coluna_citada(exp, dsl)
                ),
            );
            return None;
        }
        let t = self.check_exp(exp, esperado)?;
        Some(match esperado {
            Some(alvo) => Self::literal_no_tipo(t, alvo),
            None => t,
        })
    }

    /// O literal inteiro num lugar de float vira float (`peso > 1`).
    fn literal_no_tipo(t: TypedExp, alvo: &Type) -> TypedExp {
        match (&t.kind, sem_opcional(alvo)) {
            (TypedExpKind::Integer(n), Type::Float) => TypedExp {
                loc: t.loc,
                ty: Type::Float,
                kind: TypedExpKind::Float(*n as f64),
            },
            _ => t,
        }
    }

    /// Lê uma expressão da DSL de colunas.
    fn coluna_exp(&mut self, exp: &Exp, dsl: &Dsl, esperado: Option<&Type>) -> Option<ExpDeColuna> {
        let loc = exp_loc(exp);
        if !self.cita_coluna(exp, dsl) && Self::chama_agregacao(exp).is_none() {
            let t = self.check_exp(exp, esperado)?;
            let t = match esperado {
                Some(alvo) => Self::literal_no_tipo(t, alvo),
                None => t,
            };
            return Some(ExpDeColuna {
                loc,
                ty: t.ty.clone(),
                kind: KindDeColuna::Valor(t),
            });
        }
        let modelo = dsl.modelo.clone();
        let onde = dsl.onde;
        match exp {
            Exp::ExpVar { var, .. } if matches!(var.as_ref(), Var::VarName { .. }) => {
                let Var::VarName { name, .. } = var.as_ref() else {
                    unreachable!()
                };
                if let Some(r) = dsl.relacao(name) {
                    let dica = match r {
                        RelacaoDeModelo::PertenceA { coluna, .. } => {
                            format!(": na consulta, use a coluna '{coluna}'")
                        }
                        _ => ", e não é coluna".to_string(),
                    };
                    self.error(loc, format!("'{name}' é relação de '{modelo}'{dica}."));
                    return None;
                }
                if let Some(sym) = self.st.find_symbol(name) {
                    let o_que = match &sym.kind {
                        SymbolKind::Local { .. } | SymbolKind::ForVar => {
                            Some(("uma variável", "Renomeie a variável.".to_string()))
                        }
                        SymbolKind::Param => Some(("um parâmetro", "Renomeie o parâmetro.".to_string())),
                        SymbolKind::ModVar => {
                            Some(("uma variável do módulo", "Renomeie a variável do módulo.".to_string()))
                        }
                        SymbolKind::Module { name } => Some((
                            "um módulo importado",
                            format!("Importe o módulo com outro nome: `import {name} as outro_nome`."),
                        )),
                        SymbolKind::Global => None,
                    };
                    if let Some((o_que, saida)) = o_que {
                        self.error(
                            loc,
                            format!(
                                "'{name}' é coluna de '{modelo}' e também {o_que} aqui: dentro de `{onde}`, o nome é a coluna. {saida}"
                            ),
                        );
                        return None;
                    }
                }
                let ty = dsl.coluna(name).cloned().expect("cita_coluna conferiu");
                if let Some(onde) = self.onde_do_campo(&modelo, name) {
                    self.registra_uso(loc, onde, name, super::texto_do_tipo(&ty));
                }
                Some(ExpDeColuna {
                    loc,
                    ty,
                    kind: KindDeColuna::Coluna(name.clone()),
                })
            }
            Exp::ExpBinop { lhs, op, rhs, .. } if op == "and" || op == "or" => {
                let a = self.condicao(lhs, dsl, op)?;
                let b = self.condicao(rhs, dsl, op)?;
                let kind = if op == "and" {
                    KindDeColuna::E(Box::new(a), Box::new(b))
                } else {
                    KindDeColuna::Ou(Box::new(a), Box::new(b))
                };
                Some(ExpDeColuna {
                    loc,
                    ty: Type::Boolean,
                    kind,
                })
            }
            Exp::ExpUnop { op, exp: dentro, .. } if op == "not" => {
                let a = self.condicao(dentro, dsl, "not")?;
                Some(ExpDeColuna {
                    loc,
                    ty: Type::Boolean,
                    kind: KindDeColuna::Nao(Box::new(a)),
                })
            }
            Exp::ExpBinop { lhs, op, rhs, .. } if Comparacao::de(op).is_some() => {
                let cmp = Comparacao::de(op).expect("conferido no guarda");
                self.comparacao(loc, lhs, cmp, op, rhs, dsl)
            }
            Exp::ExpCall {
                exp: chamado,
                args: Args::ArgsFunc { args, .. },
                ..
            } => self.chamada_da_dsl(loc, exp, chamado, args, dsl),
            _ => {
                let c = self.coluna_citada(exp, dsl);
                self.error(
                    loc,
                    format!(
                        "na consulta, a coluna '{c}' entra em comparações, `and`, `or`, `not`, `== nil`, \
                         `contem`, `comeca_com`, `procura`, `em`, `entre`, `tempo.ano`/`mes`/`dia_da_semana` e nas \
                         agregações; esta expressão não tem como ir ao banco. Calcule o valor antes, numa local."
                    ),
                );
                None
            }
        }
    }

    /// Um lado de `and`/`or`/`not`: uma condição.
    fn condicao(&mut self, exp: &Exp, dsl: &Dsl, op: &str) -> Option<ExpDeColuna> {
        let c = self.coluna_exp(exp, dsl, Some(&Type::Boolean))?;
        if !c.ty.equals(&Type::Boolean) {
            self.error(
                c.loc,
                format!(
                    "`{op}` liga condições (boolean), e esta é {}.",
                    type_name(&c.ty)
                ),
            );
            return None;
        }
        Some(c)
    }

    fn comparacao(
        &mut self,
        loc: Loc,
        lhs: &Exp,
        cmp: Comparacao,
        op: &str,
        rhs: &Exp,
        dsl: &Dsl,
    ) -> Option<ExpDeColuna> {
        let nil_l = matches!(lhs, Exp::ExpNil { .. });
        let nil_r = matches!(rhs, Exp::ExpNil { .. });
        if nil_l || nil_r {
            let outro = if nil_l { rhs } else { lhs };
            if cmp.ordena() {
                self.error(loc, format!("`{op}` não compara com nil."));
                return None;
            }
            let c = self.coluna_exp(outro, dsl, None)?;
            if !matches!(c.ty, Type::Option { .. }) {
                self.error(
                    loc,
                    format!(
                        "'{}' não aceita nil ({}): `{op} nil` nunca muda.",
                        c.descricao(),
                        type_name(&c.ty)
                    ),
                );
                return None;
            }
            return Some(ExpDeColuna {
                loc,
                ty: Type::Boolean,
                kind: KindDeColuna::Nulo {
                    exp: Box::new(c),
                    negado: cmp == Comparacao::Diferente,
                },
            });
        }
        // O lado com coluna primeiro: o tipo dele é o contexto do outro
        // (o literal `10` vira decimal, `"2026-12-11"` vira data).
        let coluna_a_esquerda = self.cita_coluna(lhs, dsl) || Self::chama_agregacao(lhs).is_some();
        let (primeiro, segundo) = if coluna_a_esquerda { (lhs, rhs) } else { (rhs, lhs) };
        let a = self.coluna_exp(primeiro, dsl, None)?;
        let ctx = sem_opcional(&a.ty).clone();
        let b = self.coluna_exp(segundo, dsl, Some(&ctx))?;
        let (ta, tb) = (sem_opcional(&a.ty), sem_opcional(&b.ty));
        if !ta.equals(tb) {
            let dica = if matches!((ta, tb), (Type::Decimal, Type::Integer)) {
                " Converta com `as decimal`."
            } else if matches!((ta, tb), (Type::Float, Type::Integer)) {
                " Converta com `as float`."
            } else {
                ""
            };
            self.error(
                loc,
                format!(
                    "'{}' é {}, e o outro lado de `{op}` é {}.{dica}",
                    a.descricao(),
                    type_name(&a.ty),
                    type_name(&b.ty)
                ),
            );
            return None;
        }
        if cmp.ordena() && !ordenavel(ta) {
            self.error(loc, format!("`{op}` não ordena {}.", type_name(ta)));
            return None;
        }
        let (l, r) = if coluna_a_esquerda { (a, b) } else { (b, a) };
        Some(ExpDeColuna {
            loc,
            ty: Type::Boolean,
            kind: KindDeColuna::Compara(Box::new(l), cmp, Box::new(r)),
        })
    }

    fn chamada_da_dsl(
        &mut self,
        loc: Loc,
        chamada: &Exp,
        chamado: &Exp,
        args: &[Exp],
        dsl: &Dsl,
    ) -> Option<ExpDeColuna> {
        let modelo = dsl.modelo.clone();
        let onde = dsl.onde;
        let Exp::ExpVar { var, .. } = chamado else {
            return self.nao_vai_ao_banco(loc, chamada, dsl);
        };
        match var.as_ref() {
            // Agregação: `soma(valor)`, `contar()`.
            Var::VarName { name, .. } if Agregacao::de(name).is_some() => {
                let f = Agregacao::de(name).expect("conferido no guarda");
                if !dsl.agregados {
                    let motivo = match onde {
                        "onde" => "uma agregação não entra no `onde`, que filtra os registros antes de agrupar".to_string(),
                        "ordenar" => "ordenar por uma agregação pede `agrupar` antes".to_string(),
                        _ => format!("uma agregação não entra em `{onde}`"),
                    };
                    self.error(loc, format!("'{name}(...)': {motivo}."));
                    return None;
                }
                if self.st.find_symbol(name).is_some() {
                    self.error(
                        loc,
                        format!(
                            "'{name}' é agregação dentro de `{onde}` e também um nome deste programa: renomeie a função ou a variável."
                        ),
                    );
                    return None;
                }
                if f == Agregacao::Contar {
                    if !args.is_empty() {
                        self.error(loc, "`contar()` conta as linhas e não leva argumento.");
                        return None;
                    }
                    return Some(ExpDeColuna {
                        loc,
                        ty: Type::Integer,
                        kind: KindDeColuna::Agregado(Agregacao::Contar, None),
                    });
                }
                if !self.aridade(loc, name, 1, args) {
                    return None;
                }
                let interno = Dsl {
                    modelo: dsl.modelo.clone(),
                    meta: dsl.meta.clone(),
                    campos: dsl.campos.clone(),
                    onde: f.nome(),
                    agregados: false,
                };
                let c = self.coluna_exp(&args[0], &interno, None)?;
                let (c, ty) = self.alvo_de_agregacao(f, c)?;
                Some(ExpDeColuna {
                    loc,
                    ty,
                    kind: KindDeColuna::Agregado(f, Some(Box::new(c))),
                })
            }
            // `tempo.ano(dia)`.
            Var::VarDot { exp: base, name, .. } if self.e_modulo_tempo(base) => {
                let parte = match name.as_str() {
                    "ano" => ParteDaData::Ano,
                    "mes" => ParteDaData::Mes,
                    "dia_da_semana" => ParteDaData::DiaDaSemana,
                    _ => {
                        self.error(
                            loc,
                            format!(
                                "na consulta, de `tempo` entram `ano`, `mes` e `dia_da_semana` sobre uma coluna `data`, e não '{name}'."
                            ),
                        );
                        return None;
                    }
                };
                if !self.aridade(loc, name, 1, args) {
                    return None;
                }
                let c = self.coluna_exp(&args[0], dsl, None)?;
                if !matches!(c.kind, KindDeColuna::Coluna(_)) || !sem_opcional(&c.ty).equals(&Type::Data) {
                    self.error(
                        c.loc,
                        format!(
                            "na consulta, `tempo.{name}` recebe uma coluna `data` de '{modelo}', e '{}' é {}.",
                            c.descricao(),
                            type_name(&c.ty)
                        ),
                    );
                    return None;
                }
                let ty = if matches!(c.ty, Type::Option { .. }) {
                    opcional(Type::Integer)
                } else {
                    Type::Integer
                };
                Some(ExpDeColuna {
                    loc,
                    ty,
                    kind: KindDeColuna::Parte(parte, Box::new(c)),
                })
            }
            // `nome.contem(busca)`, `forma.em(formas)`, `valor.entre(a, b)`.
            Var::VarDot { exp: coluna, name, .. }
                if matches!(name.as_str(), "contem" | "comeca_com" | "procura" | "em" | "entre") =>
            {
                let c = self.coluna_exp(coluna, dsl, None)?;
                if !matches!(c.kind, KindDeColuna::Coluna(_) | KindDeColuna::Parte(..)) {
                    self.error(
                        c.loc,
                        format!("`{name}` vale sobre uma coluna ou uma parte de data."),
                    );
                    return None;
                }
                let base = sem_opcional(&c.ty).clone();
                let o_que = format!("o argumento de `{name}`");
                let kind = match name.as_str() {
                    "contem" | "comeca_com" | "procura" => {
                        if !base.equals(&Type::String) {
                            self.error(
                                c.loc,
                                format!(
                                    "`{name}` vale para texto, e '{}' é {}.",
                                    c.descricao(),
                                    type_name(&c.ty)
                                ),
                            );
                            return None;
                        }
                        if !self.aridade(loc, name, 1, args) {
                            return None;
                        }
                        let v = self.valor_da_dsl(&args[0], dsl, Some(&Type::String), &o_que)?;
                        if !v.ty.equals(&Type::String) {
                            self.error(
                                v.loc,
                                format!("`{name}` recebe string, e o valor é {}.", type_name(&v.ty)),
                            );
                            return None;
                        }
                        match name.as_str() {
                            "contem" => KindDeColuna::Contem(Box::new(c), v),
                            "comeca_com" => KindDeColuna::ComecaCom(Box::new(c), v),
                            _ => KindDeColuna::Procura(Box::new(c), v),
                        }
                    }
                    "em" => {
                        if !self.aridade(loc, name, 1, args) {
                            return None;
                        }
                        let lista = Type::Array {
                            elem: Box::new(base.clone()),
                        };
                        let v = self.valor_da_dsl(&args[0], dsl, Some(&lista), &o_que)?;
                        if !v.ty.equals(&lista) {
                            self.error(
                                v.loc,
                                format!(
                                    "`em` recebe {}, e o valor é {}.",
                                    type_name(&lista),
                                    type_name(&v.ty)
                                ),
                            );
                            return None;
                        }
                        KindDeColuna::Em(Box::new(c), v)
                    }
                    _ => {
                        if !ordenavel(&base) {
                            self.error(c.loc, format!("`entre` não ordena {}.", type_name(&base)));
                            return None;
                        }
                        if !self.aridade(loc, name, 2, args) {
                            return None;
                        }
                        let a = self.valor_da_dsl(&args[0], dsl, Some(&base), &o_que)?;
                        let b = self.valor_da_dsl(&args[1], dsl, Some(&base), &o_que)?;
                        for v in [&a, &b] {
                            if !v.ty.equals(&base) {
                                self.error(
                                    v.loc,
                                    format!(
                                        "`entre` sobre '{}' recebe {}, e o valor é {}.",
                                        c.descricao(),
                                        type_name(&base),
                                        type_name(&v.ty)
                                    ),
                                );
                                return None;
                            }
                        }
                        KindDeColuna::Entre(Box::new(c), a, b)
                    }
                };
                Some(ExpDeColuna {
                    loc,
                    ty: Type::Boolean,
                    kind,
                })
            }
            _ => self.nao_vai_ao_banco(loc, chamada, dsl),
        }
    }

    fn nao_vai_ao_banco(&mut self, loc: Loc, exp: &Exp, dsl: &Dsl) -> Option<ExpDeColuna> {
        let c = self.coluna_citada(exp, dsl);
        let c = if c.is_empty() { String::new() } else { format!(" '{c}'") };
        self.error(
            loc,
            format!(
                "na consulta, a coluna{c} não passa por funções do programa: só `contem`, `comeca_com`, `procura`, \
                 `em`, `entre`, `tempo.ano`/`mes`/`dia_da_semana` e as agregações vão ao banco."
            ),
        );
        None
    }

    /// `tempo` (ou o nome com que foi importado).
    fn e_modulo_tempo(&self, exp: &Exp) -> bool {
        self.dot_base_module(exp)
            .and_then(|local| self.modules.get(&local))
            .is_some_and(|m| matches!(m, ModuleRef::Capability(c) if c.titan_name == "tempo"))
    }
}
