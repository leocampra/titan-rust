//! O Active Record de um `modelo` (Titan Web, T151).
//!
//! ```text
//! local g = Gasto.criar({descricao = "Luz", valor = 32.90, ...})  -- ou criar(dados)
//! g.pago = true
//! g:salvar()                                   -- grava (novo: insere; senão, atualiza)
//! local um? = Gasto.com(categoria).buscar(id)  -- `M?`, com a relação carregada
//! Gasto.onde(pago == false).atualizar({pago = true})   -- em massa: as linhas mudadas
//! Gasto.onde(dia < limite).excluir()                   -- em massa
//! g:excluir()
//! g:ligar(tags, t)                             -- muitos para muitos (T152)
//! g:desligar(tags, t)
//! ```
//!
//! Os fins e o passo `com` passam por `consulta.rs`, como os outros; aqui
//! ficam o que é deles e os métodos do registro (`p:salvar()`,
//! `p:excluir()`), que levam dois-pontos como todo método.
//!
//! **Sem atribuição em massa** (T148): `criar(dados)` com um record que não
//! é o modelo monta o literal do modelo campo a campo, e o record não pode
//! trazer `id`, `automatico` nem `privado`; o que o modelo exige e o record
//! não traz é erro. Com um literal ou com o próprio modelo, vale o que o
//! literal permite.

use super::consulta::lista;
use super::*;
use crate::ast::{Args, Exp, Field, FieldName, Var};

/// `p:salvar()`, `p:excluir()`, `p:ligar(rel, o)` e `p:desligar(rel, o)`.
#[derive(Debug, Clone, PartialEq)]
pub enum MetodoDeRegistro {
    Salvar,
    Excluir,
    /// `g:ligar(tags, t)` (T152): a relação muitos para muitos e o registro
    /// de lá.
    Ligar { relacao: String, outro: Box<TypedExp> },
    Desligar { relacao: String, outro: Box<TypedExp> },
}

/// Os métodos de um registro.
const METODOS: [&str; 4] = ["salvar", "excluir", "ligar", "desligar"];

impl MetodoDeRegistro {
    /// Os valores do programa que o método leva.
    pub fn valores(&self) -> Vec<&TypedExp> {
        match self {
            MetodoDeRegistro::Ligar { outro, .. } | MetodoDeRegistro::Desligar { outro, .. } => vec![outro],
            _ => Vec::new(),
        }
    }
}

/// `dados.campo`, `dados`: lido uma vez por campo sem efeito.
fn e_caminho(exp: &Exp) -> bool {
    match exp {
        Exp::ExpVar { var, .. } => match var.as_ref() {
            Var::VarName { .. } => true,
            Var::VarDot { exp, .. } => e_caminho(exp),
            Var::VarBracket { .. } => false,
        },
        _ => false,
    }
}

impl Checker {
    /// O modelo de um valor (`p: Gasto`), e não de um nome de modelo.
    fn modelo_do_valor(&self, ty: &Type) -> Option<String> {
        match ty {
            Type::Record { name, .. } if self.modelo_do_record(name).is_some() => Some(name.clone()),
            _ => None,
        }
    }

    /// `p:salvar()`, `p:excluir()` e a dica para `p.salvar()`. `None`
    /// quando não é método de registro: a chamada segue o caminho comum.
    pub(super) fn talvez_metodo_de_registro(
        &mut self,
        loc: &Loc,
        callee: &Exp,
        args: &Args,
    ) -> Option<Option<(TypedExp, Vec<Type>)>> {
        match args {
            Args::ArgsMethod {
                method,
                args: arg_exps,
                ..
            } => {
                if !METODOS.contains(&method.as_str()) {
                    return None;
                }
                // Tipa o receptor sem deixar rastro se ele não for um
                // registro: o caminho comum o tipa de novo e diz o erro.
                let ja_relatados = self.errors.len();
                let alvo = self.check_exp(callee, None);
                let ty = alvo.as_ref().map(|a| a.ty.clone());
                let Some((alvo, modelo)) =
                    alvo.and_then(|a| self.modelo_do_valor(&a.ty).map(|m| (a, m)))
                else {
                    if let Some(Type::Option { base }) = &ty
                        && let Some(m) = self.modelo_do_valor(base)
                    {
                        self.errors.truncate(ja_relatados);
                        let args = if arg_exps.is_empty() { "" } else { "..." };
                        self.error(
                            *loc,
                            format!(
                                "o valor é {m}? e pode ser nil: teste com `if ... ~= nil then` antes de `:{method}({args})`."
                            ),
                        );
                        return Some(None);
                    }
                    self.errors.truncate(ja_relatados);
                    return None;
                };
                let metodo = match method.as_str() {
                    "salvar" | "excluir" => {
                        if !arg_exps.is_empty() {
                            self.error(*loc, format!("`{method}` não recebe argumentos."));
                            return Some(None);
                        }
                        if method == "excluir" {
                            MetodoDeRegistro::Excluir
                        } else if self.salvar_muda(*loc, callee) {
                            MetodoDeRegistro::Salvar
                        } else {
                            return Some(None);
                        }
                    }
                    _ => {
                        let Some((relacao, outro)) = self.ligacao_do_metodo(*loc, &modelo, method, arg_exps) else {
                            return Some(None);
                        };
                        let outro = Box::new(outro);
                        if method == "ligar" {
                            MetodoDeRegistro::Ligar { relacao, outro }
                        } else {
                            MetodoDeRegistro::Desligar { relacao, outro }
                        }
                    }
                };
                Some(Some((
                    TypedExp {
                        loc: *loc,
                        ty: Type::Nil,
                        kind: TypedExpKind::MetodoDeRegistro {
                            alvo: Box::new(alvo),
                            modelo,
                            metodo,
                        },
                    },
                    Vec::new(),
                )))
            }
            Args::ArgsFunc { .. } => {
                let Exp::ExpVar { var, .. } = callee else {
                    return None;
                };
                let Var::VarDot { exp: base, name, .. } = var.as_ref() else {
                    return None;
                };
                if !METODOS.contains(&name.as_str()) || !e_caminho(base) {
                    return None;
                }
                let ja_relatados = self.errors.len();
                let ty = self.check_exp(base, None).map(|t| t.ty);
                self.errors.truncate(ja_relatados);
                let modelo = ty.and_then(|t| self.modelo_do_valor(sem_opcional_de(&t)))?;
                let args = if matches!(name.as_str(), "ligar" | "desligar") { "..." } else { "" };
                self.error(
                    *loc,
                    format!(
                        "o método de um registro de '{modelo}' vai com dois-pontos: escreva ':{name}({args})', e não '.{name}({args})'."
                    ),
                );
                Some(None)
            }
        }
    }

    /// `ligar(tags, t)`/`desligar(tags, t)`: uma relação muitos para muitos
    /// do modelo e um registro do modelo de lá. `None` depois de relatar o
    /// erro.
    fn ligacao_do_metodo(
        &mut self,
        loc: Loc,
        modelo: &str,
        method: &str,
        args: &[Exp],
    ) -> Option<(String, TypedExp)> {
        let meta = self.modelo_do_record(modelo)?.clone();
        let muitos: Vec<&str> = meta
            .relacoes
            .iter()
            .filter(|r| matches!(r, RelacaoDeModelo::MuitosParaMuitos { .. }))
            .map(|r| r.campo())
            .collect();
        let quais = if muitos.is_empty() {
            format!("'{modelo}' não tem relação muitos para muitos")
        } else {
            format!("as de '{modelo}' são {}", lista(&muitos))
        };
        let [rel, outro] = args else {
            self.error(
                loc,
                format!(
                    "`{method}` recebe a relação muitos para muitos e o registro de lá, como `g:{method}({}, x)`: {quais}.",
                    muitos.first().copied().unwrap_or("tags")
                ),
            );
            return None;
        };
        let nome = match rel {
            Exp::ExpVar { var, .. } => match var.as_ref() {
                Var::VarName { name, .. } => Some(name.clone()),
                _ => None,
            },
            _ => None,
        };
        let Some(nome) = nome else {
            self.error(exp_loc(rel), format!("o primeiro argumento de `{method}` é o nome de uma relação muitos para muitos: {quais}."));
            return None;
        };
        let alvo = match meta.relacoes.iter().find(|r| r.campo() == nome) {
            Some(RelacaoDeModelo::MuitosParaMuitos { alvo, .. }) => alvo.nome.clone(),
            Some(RelacaoDeModelo::PertenceA { coluna, .. }) => {
                self.error(
                    exp_loc(rel),
                    format!("'{nome}' é \"pertence a\", e não muitos para muitos: mude '{coluna}' e salve."),
                );
                return None;
            }
            Some(RelacaoDeModelo::TemMuitos { alvo, coluna_de_la, .. }) => {
                self.error(
                    exp_loc(rel),
                    format!(
                        "'{nome}' é \"tem muitos\", e não muitos para muitos: mude o '{coluna_de_la}' do registro de '{}' e salve-o.",
                        alvo.nome
                    ),
                );
                return None;
            }
            None => {
                self.error(exp_loc(rel), format!("'{modelo}' não tem a relação '{nome}': {quais}."));
                return None;
            }
        };
        let esperado = self.tipo_nominal_completo(&alvo)?;
        let typed = self.check_exp(outro, Some(&esperado))?;
        let e_de_la = |t: &Type| matches!(t, Type::Record { name, .. } if *name == alvo);
        if !e_de_la(&typed.ty) {
            let msg = match &typed.ty {
                Type::Option { base } if e_de_la(base) => format!(
                    "o valor é {alvo}? e pode ser nil: teste com `if ... ~= nil then` antes de `:{method}(...)`."
                ),
                outro_ty => format!(
                    "`{method}({nome}, ...)` recebe um registro de '{alvo}', e o valor é {}.",
                    type_name(outro_ty)
                ),
            };
            self.error(typed.loc, msg);
            return None;
        }
        Some((nome, typed))
    }

    /// O `salvar` muda o registro (o `id` e o `automatico` de um novo):
    /// precisa de um lugar que muda, cuja raiz é uma `local` ou a variável
    /// de um `for`. Um valor calculado (`Gasto.buscar(1)`) não tem lugar, e
    /// também serve.
    fn salvar_muda(&mut self, loc: Loc, alvo: &Exp) -> bool {
        let Exp::ExpVar { var, .. } = alvo else {
            return true;
        };
        let Some(raiz) = root_var_name(var) else {
            return true;
        };
        match self.st.find_symbol(&raiz).map(|s| s.kind.clone()) {
            Some(SymbolKind::Local { decl_id }) => {
                self.assigned.insert(decl_id);
                true
            }
            Some(SymbolKind::ForVar) => true,
            _ => {
                self.error(
                    loc,
                    format!(
                        "`salvar` muda '{raiz}' (o `id` e o `automatico` de um registro novo), e \
                         um parâmetro não muda: copie-o num `local` antes (`local copia = {raiz}`)."
                    ),
                );
                false
            }
        }
    }

    /// Os nomes de `com(...)`: relações do modelo, um nível só.
    pub(super) fn relacoes_do_com(
        &mut self,
        loc: Loc,
        meta: &MetaModelo,
        args: &[Exp],
    ) -> Option<Vec<String>> {
        let nomes: Vec<&str> = meta.relacoes.iter().map(|r| r.campo()).collect();
        let quais = if nomes.is_empty() {
            format!("'{}' não tem relações", meta.nome)
        } else {
            format!("as relações de '{}' são {}", meta.nome, lista(&nomes))
        };
        if args.is_empty() {
            self.error(loc, format!("`com` precisa de ao menos uma relação: {quais}."));
            return None;
        }
        let mut rels: Vec<String> = Vec::new();
        for a in args {
            let nome = match a {
                Exp::ExpVar { var, .. } => match var.as_ref() {
                    Var::VarName { name, .. } => Some(name.as_str()),
                    _ => None,
                },
                _ => None,
            };
            let Some(nome) = nome else {
                self.error(
                    exp_loc(a),
                    format!("`com` recebe o nome de uma relação, um nível só: {quais}."),
                );
                return None;
            };
            if !nomes.contains(&nome) {
                let msg = if meta.coluna(nome).is_some() {
                    format!("'{nome}' é coluna de '{}', e não relação: {quais}.", meta.nome)
                } else {
                    format!("'{}' não tem a relação '{nome}': {quais}.", meta.nome)
                };
                self.error(exp_loc(a), msg);
                return None;
            }
            if rels.iter().any(|r| r == nome) {
                self.error(exp_loc(a), format!("a relação '{nome}' já está no `com`."));
                return None;
            }
            rels.push(nome.to_string());
        }
        Some(rels)
    }

    /// `atualizar({pago = true, nota = nil})`: colunas do modelo (sem o
    /// `id`), com valores do programa no tipo de cada uma.
    pub(super) fn campos_do_atualizar(
        &mut self,
        arg: &Exp,
        meta: &MetaModelo,
        campos: &[(String, Type)],
    ) -> Option<Vec<(String, TypedExp, Vec<crate::ast::Regra>)>> {
        let m = &meta.nome;
        let regras = self.regras_do_record(m);
        let Exp::ExpInitList { loc, fields } = arg else {
            self.error(
                exp_loc(arg),
                "`atualizar` recebe os campos com os valores novos, como `atualizar({pago = true})`.",
            );
            return None;
        };
        if fields.is_empty() {
            self.error(*loc, "`atualizar` precisa de ao menos um campo.");
            return None;
        }
        let mut out: Vec<(String, TypedExp, Vec<crate::ast::Regra>)> = Vec::new();
        for f in fields {
            let FieldName::Name(n) = &f.name else {
                self.error(f.loc, "`atualizar` recebe `campo = valor`.");
                return None;
            };
            if out.iter().any(|(c, _, _)| c == n) {
                self.error(f.loc, format!("o campo '{n}' aparece duas vezes no `atualizar`."));
                return None;
            }
            if n == "id" {
                self.error(f.loc, "o `id` de um registro não muda.");
                return None;
            }
            if let Some(r) = meta.relacoes.iter().find(|r| r.campo() == n) {
                let msg = match r {
                    RelacaoDeModelo::PertenceA { coluna, .. } => {
                        format!("'{n}' é relação de '{m}': atualize a coluna '{coluna}'.")
                    }
                    _ => format!("'{n}' é relação de '{m}', e não coluna."),
                };
                self.error(f.loc, msg);
                return None;
            }
            let Some(pos) = campos.iter().position(|(c, _)| c == n) else {
                self.error(f.loc, format!("'{m}' não tem o campo '{n}'."));
                return None;
            };
            let ty = &campos[pos].1;
            let regras_do_campo = regras.as_ref().and_then(|rs| rs.get(pos)).cloned().unwrap_or_default();
            let t = self.check_exp(&f.exp, Some(ty))?;
            let t = Self::widen_to_option(ty, t);
            if !ty.compatible(&t.ty) {
                self.error(
                    t.loc,
                    format!(
                        "o campo '{n}' de '{m}' é {}, e o valor é {}.",
                        type_name(ty),
                        type_name(&t.ty)
                    ),
                );
                return None;
            }
            out.push((n.clone(), t, regras_do_campo));
        }
        Some(out)
    }

    /// Os dados de `criar`: um literal do modelo, um valor do modelo, ou um
    /// record com campos dele (o literal é montado aqui, campo a campo).
    pub(super) fn dados_do_criar(
        &mut self,
        arg: &Exp,
        modelo: &str,
        meta: &MetaModelo,
        tipo: &Type,
    ) -> Option<TypedExp> {
        if let Exp::ExpInitList { .. } = arg {
            return self.check_exp(arg, Some(tipo));
        }
        let t = self.check_exp(arg, Some(tipo))?;
        if t.ty.equals(tipo) {
            return Some(t);
        }
        let Type::Record { name: r, fields } = &t.ty else {
            self.error(
                t.loc,
                format!(
                    "`criar` recebe um literal de '{modelo}', um '{modelo}' ou um record com os \
                     campos dele, e o valor é {}.",
                    type_name(&t.ty)
                ),
            );
            return None;
        };
        if self.modelo_do_record(r).is_some() {
            self.error(t.loc, format!("'{r}' é outro modelo: `{modelo}.criar` recebe dados de '{modelo}'."));
            return None;
        }
        if !e_caminho(arg) {
            self.error(
                t.loc,
                format!("guarde os dados num `local` antes de `criar`: cada campo de '{r}' é lido dele."),
            );
            return None;
        }
        let campos_do_modelo = self.campos_do_record(modelo, &[]);
        let mut ok = true;
        let mut lit: Vec<Field> = Vec::new();
        for (c, cty) in fields {
            let problema = if let Some(rel) = meta.relacoes.iter().find(|x| x.campo() == c) {
                Some(match rel {
                    RelacaoDeModelo::PertenceA { coluna, .. } => {
                        format!("'{c}' é relação de '{modelo}': o record traz a coluna, '{coluna}'")
                    }
                    _ => format!("'{c}' é relação de '{modelo}', e não vem no `criar`"),
                })
            } else {
                match meta.coluna(c) {
                    None => Some(format!("'{modelo}' não tem o campo '{c}'")),
                    Some(_) if c == "id" => Some(format!("o `id` de '{modelo}' é do banco")),
                    Some(col) if col.automatico => Some(format!(
                        "'{c}' é `automatico` em '{modelo}' e não vem em massa"
                    )),
                    Some(col) if col.privado => Some(format!(
                        "'{c}' é `privado` em '{modelo}' e não vem em massa: preencha-o no programa"
                    )),
                    Some(_) => {
                        let mty = campos_do_modelo
                            .iter()
                            .find(|(n, _)| n == c)
                            .map(|(_, t)| t.clone())
                            .unwrap_or(Type::Nil);
                        let cabe = mty.equals(cty) || sem_opcional_de(&mty).equals(cty);
                        (!cabe).then(|| {
                            format!(
                                "'{c}' é {} em '{r}' e {} em '{modelo}'",
                                type_name(cty),
                                type_name(&mty)
                            )
                        })
                    }
                }
            };
            match problema {
                Some(p) => {
                    self.error(t.loc, format!("`{modelo}.criar` com '{r}': {p}."));
                    ok = false;
                }
                None => lit.push(Field {
                    loc: t.loc,
                    name: FieldName::Name(c.clone()),
                    exp: Exp::ExpVar {
                        loc: t.loc,
                        var: Box::new(Var::VarDot {
                            loc: t.loc,
                            exp: Box::new(arg.clone()),
                            name: c.clone(),
                        }),
                    },
                }),
            }
        }
        // O que o record não traz: nil no opcional; o literal completa o
        // `automatico` e o que tem `padrao`; o resto é erro.
        let regras = self.regras_do_record(modelo);
        for col in &meta.colunas {
            if col.campo == "id" || col.automatico || fields.iter().any(|(n, _)| *n == col.campo) {
                continue;
            }
            let tem_padrao = regras
                .as_ref()
                .and_then(|rs| {
                    let pos = campos_do_modelo.iter().position(|(n, _)| *n == col.campo)?;
                    rs.get(pos)
                })
                .is_some_and(|r| crate::regras::padrao(r).is_some());
            if tem_padrao || col.padrao.is_some() {
                continue;
            }
            if col.nulo {
                lit.push(Field {
                    loc: t.loc,
                    name: FieldName::Name(col.campo.clone()),
                    exp: Exp::ExpNil { loc: t.loc },
                });
                continue;
            }
            self.error(
                t.loc,
                format!("`{modelo}.criar` com '{r}': '{r}' não tem o campo '{}', que '{modelo}' exige.", col.campo),
            );
            ok = false;
        }
        if !ok {
            return None;
        }
        self.check_exp(
            &Exp::ExpInitList {
                loc: t.loc,
                fields: lit,
            },
            Some(tipo),
        )
    }
}

fn sem_opcional_de(ty: &Type) -> &Type {
    match ty {
        Type::Option { base } => base,
        t => t,
    }
}
