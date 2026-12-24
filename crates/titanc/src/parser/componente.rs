//! O desaçúcar de `componente` (Titan Web, T135).
//!
//! ```text
//! componente Contador                 record Contador                    -- o tipo: as props
//!     prop inicial: integer               inicial: integer
//!     estado n: integer = inicial     end
//!     function soma()                 record ContadorInstancia          -- props + estado
//!         n = n + inicial                 inicial: integer
//!     end                                 n: integer
//!     visao "contador.html"           end
//! end                                 function ContadorInstancia.novo(props: Contador): ContadorInstancia
//!                                         return {inicial = props.inicial, n = props.inicial}
//!                                     end
//!                                     function ContadorInstancia:soma()
//!                                         self.n = self.n + self.inicial
//!                                     end
//!                                     + o nó `TopLevelComponente`, para o template
//! ```
//!
//! Dentro das funções, um nome de prop ou de estado vira `self.nome`, e a
//! chamada de outra função do componente vira `self:f(...)`. Os nós novos
//! são os de sempre (record, função associada e método, ADR 0032): o
//! checker, os efeitos e os dois codegens os tratam sem saber que vieram de
//! um componente. O que o desaçúcar confere é o que só faz sentido aqui:
//! prop só de leitura, local que esconderia uma prop, valor inicial do
//! estado que lê outro estado.

use std::collections::HashMap;

use super::ParseError;
use crate::ast::{
    Args, ArquivoDoComponente, Componente, Decl, Exp, Field, FieldName, Loc, MatchArm, Pattern,
    Regra, Stat, Then, TopLevel, Type, Var,
};

/// O componente como o parser o leu, antes do desaçúcar.
pub(super) struct ComponenteBruto {
    pub loc: Loc,
    pub nome: String,
    pub props: Vec<Decl>,
    pub regras: Vec<Vec<Regra>>,
    pub estados: Vec<(Decl, Exp)>,
    pub funcoes: Vec<FuncaoBruta>,
    pub visao: Option<ArquivoDoComponente>,
    pub estilo: Option<ArquivoDoComponente>,
}

pub(super) struct FuncaoBruta {
    pub loc: Loc,
    pub name: String,
    pub params: Vec<Decl>,
    pub rettypes: Vec<Type>,
    pub block: Stat,
}

#[derive(Clone, Copy, PartialEq)]
enum Membro {
    Prop,
    Estado,
    Funcao,
}

impl Membro {
    fn descricao(self) -> &'static str {
        match self {
            Membro::Prop => "a prop",
            Membro::Estado => "o estado",
            Membro::Funcao => "a função",
        }
    }
}

/// Onde a reescrita está: no corpo de uma função (`self` existe) ou no
/// valor inicial de um estado (só as props, por `props.nome`).
#[derive(Clone, Copy, PartialEq)]
enum Modo {
    Metodo,
    Inicial,
}

struct Reescrita<'a> {
    nome: &'a str,
    membros: &'a HashMap<String, Membro>,
    modo: Modo,
}

fn erro(loc: Loc, message: String) -> ParseError {
    ParseError { message, loc }
}

pub(super) fn desacucara(c: ComponenteBruto) -> Result<Vec<TopLevel>, ParseError> {
    let instancia = Componente::nome_da_instancia(&c.nome);

    // Os nomes de prop, estado e função vivem no mesmo espaço: no template e
    // nas funções, `x` tem de ser uma coisa só.
    let mut membros: HashMap<String, Membro> = HashMap::new();
    let todos = c
        .props
        .iter()
        .map(|d| (d.name.clone(), d.loc, Membro::Prop))
        .chain(c.estados.iter().map(|(d, _)| (d.name.clone(), d.loc, Membro::Estado)))
        .chain(c.funcoes.iter().map(|f| (f.name.clone(), f.loc, Membro::Funcao)));
    for (nome, loc, membro) in todos {
        if nome == "self" {
            return Err(erro(loc, "'self' é o nome da instância dentro do componente; escolha outro.".into()));
        }
        if let Some(anterior) = membros.insert(nome.clone(), membro) {
            return Err(erro(
                loc,
                format!(
                    "'{nome}' já é {} do componente '{}'; props, estados e funções têm nomes distintos.",
                    anterior.descricao(),
                    c.nome
                ),
            ));
        }
    }

    let mut saida = Vec::new();

    // 1. O tipo do componente: as props, com as regras (inclusive `padrao`).
    saida.push(TopLevel::TopLevelRecord {
        loc: c.loc,
        name: c.nome.clone(),
        fields: c.props.clone(),
        regras: c.regras.clone(),
    });

    // 2. A instância: as props e o estado.
    let mut campos = c.props.clone();
    campos.extend(c.estados.iter().map(|(d, _)| d.clone()));
    let n = campos.len();
    saida.push(TopLevel::TopLevelRecord {
        loc: c.loc,
        name: instancia.clone(),
        fields: campos,
        regras: vec![Vec::new(); n],
    });

    // 3. O construtor: copia as props e calcula o estado inicial.
    let inicial = Reescrita { nome: &c.nome, membros: &membros, modo: Modo::Inicial };
    let mut iniciais = Vec::new();
    for d in &c.props {
        iniciais.push(Field {
            loc: d.loc,
            name: FieldName::Name(d.name.clone()),
            exp: campo_de_props(d.loc, &d.name),
        });
    }
    for (d, valor) in &c.estados {
        iniciais.push(Field {
            loc: d.loc,
            name: FieldName::Name(d.name.clone()),
            exp: inicial.exp(valor.clone())?,
        });
    }
    saida.push(TopLevel::TopLevelStatic {
        loc: c.loc,
        class: instancia.clone(),
        name: "novo".to_string(),
        params: vec![Decl {
            loc: c.loc,
            name: "props".to_string(),
            r#type: Some(Type::TypeName { loc: c.loc, name: c.nome.clone() }),
            option: false,
        }],
        rettypes: vec![Type::TypeName { loc: c.loc, name: instancia.clone() }],
        block: Stat::StatBlock {
            loc: c.loc,
            stats: vec![Stat::StatReturn {
                loc: c.loc,
                exps: vec![Exp::ExpInitList { loc: c.loc, fields: iniciais }],
            }],
        },
    });

    // 4. As funções, como métodos da instância.
    let metodo = Reescrita { nome: &c.nome, membros: &membros, modo: Modo::Metodo };
    let mut assinaturas = std::collections::BTreeMap::new();
    for f in c.funcoes {
        for p in &f.params {
            metodo.confere_declaracao(p)?;
        }
        assinaturas.insert(f.name.clone(), f.params.clone());
        saida.push(TopLevel::TopLevelMethod {
            loc: f.loc,
            class: instancia.clone(),
            name: f.name,
            params: f.params,
            rettypes: f.rettypes,
            block: metodo.stat(f.block)?,
        });
    }

    // 5. O marcador, para o template e o build do cliente.
    let funcoes = membros
        .iter()
        .filter(|(_, m)| **m == Membro::Funcao)
        .map(|(n, _)| n.clone());
    let mut funcoes: Vec<String> = funcoes.collect();
    funcoes.sort();
    saida.push(TopLevel::TopLevelComponente(Componente {
        loc: c.loc,
        nome: c.nome,
        instancia,
        props: c.props,
        estados: c.estados.into_iter().map(|(d, _)| d).collect(),
        funcoes,
        assinaturas,
        visao: c.visao,
        estilo: c.estilo,
        interativo: false,
    }));
    Ok(saida)
}

fn membros_de(c: &Componente) -> HashMap<String, Membro> {
    let mut membros = HashMap::new();
    for d in &c.props {
        membros.insert(d.name.clone(), Membro::Prop);
    }
    for d in &c.estados {
        membros.insert(d.name.clone(), Membro::Estado);
    }
    for f in &c.funcoes {
        membros.insert(f.clone(), Membro::Funcao);
    }
    membros
}

/// Ver `parser::reescreve_no_componente`.
pub(super) fn reescreve(c: &Componente, exp: Exp) -> Result<Exp, ParseError> {
    let membros = membros_de(c);
    Reescrita { nome: &c.nome, membros: &membros, modo: Modo::Metodo }.exp(exp)
}

/// Ver `parser::confere_nome_no_componente`.
pub(super) fn confere_nome(c: &Componente, decl: &Decl) -> Result<(), ParseError> {
    let membros = membros_de(c);
    Reescrita { nome: &c.nome, membros: &membros, modo: Modo::Metodo }.confere_declaracao(decl)
}

fn var_exp(loc: Loc, name: &str) -> Exp {
    Exp::ExpVar { loc, var: Box::new(Var::VarName { loc, name: name.to_string() }) }
}

/// `props.nome`, no construtor.
fn campo_de_props(loc: Loc, nome: &str) -> Exp {
    Exp::ExpVar {
        loc,
        var: Box::new(Var::VarDot { loc, exp: Box::new(var_exp(loc, "props")), name: nome.to_string() }),
    }
}

/// O nome na raiz de um lugar: `xs` em `xs[i].nome`.
fn raiz(var: &Var) -> Option<(&str, Loc)> {
    match var {
        Var::VarName { loc, name } => Some((name, *loc)),
        Var::VarDot { exp, .. } | Var::VarBracket { exp1: exp, .. } => match exp.as_ref() {
            Exp::ExpVar { var, .. } => raiz(var),
            _ => None,
        },
    }
}

impl Reescrita<'_> {
    fn membro(&self, nome: &str) -> Option<Membro> {
        self.membros.get(nome).copied()
    }

    /// Uma local, um parâmetro ou um nome ligado num `for`/`match` não pode
    /// esconder um membro do componente: `x` no corpo seria ambíguo.
    fn confere_declaracao(&self, d: &Decl) -> Result<(), ParseError> {
        if let Some(m) = self.membro(&d.name) {
            return Err(erro(
                d.loc,
                format!(
                    "'{}' esconderia {} '{}' do componente '{}'; use outro nome.",
                    d.name,
                    m.descricao(),
                    d.name,
                    self.nome
                ),
            ));
        }
        Ok(())
    }

    fn stat(&self, s: Stat) -> Result<Stat, ParseError> {
        Ok(match s {
            Stat::StatBlock { loc, stats } => Stat::StatBlock {
                loc,
                stats: stats.into_iter().map(|s| self.stat(s)).collect::<Result<_, _>>()?,
            },
            Stat::StatWhile { loc, condition, block } => Stat::StatWhile {
                loc,
                condition: self.exp(condition)?,
                block: Box::new(self.stat(*block)?),
            },
            Stat::StatRepeat { loc, block, condition } => Stat::StatRepeat {
                loc,
                block: Box::new(self.stat(*block)?),
                condition: self.exp(condition)?,
            },
            Stat::StatIf { loc, thens, elsestat } => Stat::StatIf {
                loc,
                thens: thens
                    .into_iter()
                    .map(|t| {
                        Ok(Then { loc: t.loc, condition: self.exp(t.condition)?, block: self.stat(t.block)? })
                    })
                    .collect::<Result<_, ParseError>>()?,
                elsestat: match elsestat {
                    Some(e) => Some(Box::new(self.stat(*e)?)),
                    None => None,
                },
            },
            Stat::StatFor { loc, decl, start, finish, inc, block } => {
                self.confere_declaracao(&decl)?;
                Stat::StatFor {
                    loc,
                    decl,
                    start: Box::new(self.exp(*start)?),
                    finish: Box::new(self.exp(*finish)?),
                    inc: match inc {
                        Some(e) => Some(Box::new(self.exp(*e)?)),
                        None => None,
                    },
                    block: Box::new(self.stat(*block)?),
                }
            }
            Stat::StatForIn { loc, decls, exp, block } => {
                for d in &decls {
                    self.confere_declaracao(d)?;
                }
                Stat::StatForIn { loc, decls, exp: Box::new(self.exp(*exp)?), block: Box::new(self.stat(*block)?) }
            }
            Stat::StatAssign { loc, vars, exps } => {
                for v in &vars {
                    if let Some((nome, vloc)) = raiz(v)
                        && self.membro(nome) == Some(Membro::Prop)
                    {
                        return Err(erro(
                            vloc,
                            format!(
                                "a prop '{nome}' é só de leitura: quem a define é quem usa o \
                                 componente. Para um valor que muda, declare um `estado`."
                            ),
                        ));
                    }
                }
                Stat::StatAssign {
                    loc,
                    vars: vars.into_iter().map(|v| self.var(v)).collect::<Result<_, _>>()?,
                    exps: exps.into_iter().map(|e| self.exp(e)).collect::<Result<_, _>>()?,
                }
            }
            Stat::StatDecl { loc, decls, exps } => {
                for d in &decls {
                    self.confere_declaracao(d)?;
                }
                Stat::StatDecl { loc, decls, exps: exps.into_iter().map(|e| self.exp(e)).collect::<Result<_, _>>()? }
            }
            Stat::StatCall { loc, callexp } => Stat::StatCall { loc, callexp: self.exp(callexp)? },
            Stat::StatReturn { loc, exps } => {
                Stat::StatReturn { loc, exps: exps.into_iter().map(|e| self.exp(e)).collect::<Result<_, _>>()? }
            }
            s @ (Stat::StatBreak { .. } | Stat::StatContinue { .. }) => s,
            Stat::StatMatch { loc, exp, arms } => Stat::StatMatch {
                loc,
                exp: Box::new(self.exp(*exp)?),
                arms: arms
                    .into_iter()
                    .map(|a| {
                        self.confere_padrao(&a.pattern)?;
                        Ok(MatchArm { loc: a.loc, pattern: a.pattern, body: self.stat(a.body)? })
                    })
                    .collect::<Result<_, ParseError>>()?,
            },
        })
    }

    fn confere_padrao(&self, p: &Pattern) -> Result<(), ParseError> {
        if let Pattern::Variant { fields, .. } = p {
            for d in fields {
                self.confere_declaracao(d)?;
            }
        }
        Ok(())
    }

    fn var(&self, v: Var) -> Result<Var, ParseError> {
        Ok(match v {
            Var::VarName { loc, name } => match self.membro(&name) {
                Some(Membro::Prop | Membro::Estado) if self.modo == Modo::Metodo => {
                    Var::VarDot { loc, exp: Box::new(var_exp(loc, "self")), name }
                }
                Some(Membro::Prop) => {
                    Var::VarDot { loc, exp: Box::new(var_exp(loc, "props")), name }
                }
                Some(Membro::Estado) => {
                    return Err(erro(
                        loc,
                        format!(
                            "o valor inicial de um estado só lê as props, e '{name}' é outro estado \
                             do componente '{}'.",
                            self.nome
                        ),
                    ));
                }
                _ => Var::VarName { loc, name },
            },
            Var::VarDot { loc, exp, name } => Var::VarDot { loc, exp: Box::new(self.exp(*exp)?), name },
            Var::VarBracket { loc, exp1, exp2 } => {
                Var::VarBracket { loc, exp1: Box::new(self.exp(*exp1)?), exp2: Box::new(self.exp(*exp2)?) }
            }
        })
    }

    fn exps(&self, es: Vec<Exp>) -> Result<Vec<Exp>, ParseError> {
        es.into_iter().map(|e| self.exp(e)).collect()
    }

    fn exp(&self, e: Exp) -> Result<Exp, ParseError> {
        Ok(match e {
            Exp::ExpCall { loc, exp, args } => {
                // `f(...)`, com `f` função do componente, vira `self:f(...)`.
                if let Exp::ExpVar { var, .. } = exp.as_ref()
                    && let Var::VarName { name, loc: nloc } = var.as_ref()
                    && self.membro(name) == Some(Membro::Funcao)
                    && let Args::ArgsFunc { args: lista, .. } = &args
                {
                    if self.modo == Modo::Inicial {
                        return Err(erro(
                            *nloc,
                            format!(
                                "o valor inicial de um estado não chama funções do componente \
                                 ('{name}'): ele é calculado antes de a instância existir."
                            ),
                        ));
                    }
                    return Ok(Exp::ExpCall {
                        loc,
                        exp: Box::new(var_exp(*nloc, "self")),
                        args: Args::ArgsMethod { loc: *nloc, method: name.clone(), args: self.exps(lista.clone())? },
                    });
                }
                let args = match args {
                    Args::ArgsFunc { loc, args } => Args::ArgsFunc { loc, args: self.exps(args)? },
                    Args::ArgsMethod { loc, method, args } => {
                        Args::ArgsMethod { loc, method, args: self.exps(args)? }
                    }
                };
                Exp::ExpCall { loc, exp: Box::new(self.exp(*exp)?), args }
            }
            Exp::ExpVar { loc, var } => Exp::ExpVar { loc, var: Box::new(self.var(*var)?) },
            Exp::ExpInitList { loc, fields } => Exp::ExpInitList {
                loc,
                fields: fields
                    .into_iter()
                    .map(|f| {
                        let name = match f.name {
                            FieldName::Key(k) => FieldName::Key(Box::new(self.exp(*k)?)),
                            outro => outro,
                        };
                        Ok(Field { loc: f.loc, name, exp: self.exp(f.exp)? })
                    })
                    .collect::<Result<_, ParseError>>()?,
            },
            Exp::ExpUnop { loc, op, exp } => Exp::ExpUnop { loc, op, exp: Box::new(self.exp(*exp)?) },
            Exp::ExpConcat { loc, exps } => Exp::ExpConcat { loc, exps: self.exps(exps)? },
            Exp::ExpBinop { loc, lhs, op, rhs } => {
                Exp::ExpBinop { loc, lhs: Box::new(self.exp(*lhs)?), op, rhs: Box::new(self.exp(*rhs)?) }
            }
            Exp::ExpCast { loc, exp, target } => Exp::ExpCast { loc, exp: Box::new(self.exp(*exp)?), target },
            Exp::ExpAdjust { loc, exp } => Exp::ExpAdjust { loc, exp: Box::new(self.exp(*exp)?) },
            Exp::ExpExtra { loc, exp, index, r#type } => {
                Exp::ExpExtra { loc, exp: Box::new(self.exp(*exp)?), index, r#type }
            }
            Exp::ExpMatch { loc, exp, arms } => Exp::ExpMatch {
                loc,
                exp: Box::new(self.exp(*exp)?),
                arms: arms
                    .into_iter()
                    .map(|a| {
                        self.confere_padrao(&a.pattern)?;
                        Ok(MatchArm { loc: a.loc, pattern: a.pattern, body: self.exp(a.body)? })
                    })
                    .collect::<Result<_, ParseError>>()?,
            },
            e @ (Exp::ExpNil { .. }
            | Exp::ExpBool { .. }
            | Exp::ExpInteger { .. }
            | Exp::ExpFloat { .. }
            | Exp::ExpString { .. }) => e,
        })
    }
}
