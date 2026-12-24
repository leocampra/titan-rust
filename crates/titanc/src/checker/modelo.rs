//! O `modelo` (Titan Web, T148): a expansão em record e os metadados.
//!
//! ```text
//! modelo Gasto                          record Gasto
//!     descricao: string  tamanho 1..200     id: integer              (padrão 0)
//!     valor: decimal     casas 2            descricao: string        tamanho 1..200
//!     categoria: Categoria                  valor: decimal
//!     nota: string?      privado            categoria_id: integer
//! end                                       categoria: <relação Categoria>
//!                                           nota: string?
//!                                       end
//!                                       + TypedTopLevel::Modelo (tabela, colunas, relações)
//! ```
//!
//! A expansão ([`expande`]) é do checker, e não do parser: só aqui se sabe
//! se o tipo de um campo é outro modelo (relação), um enum (coluna de texto)
//! ou um record (erro), inclusive vindo de outro módulo. Ela roda antes de
//! tudo e devolve o programa com o `record` no lugar, que segue pelo checker
//! e pelos codegens como qualquer record. Os metadados
//! ([`Checker::conferir_modelos`]) saem depois de os records terem tipo.
//!
//! A relação é o tipo [`Type::Relacao`]: ler `g.categoria` dá a
//! `Categoria`, por um nó que aborta se a consulta não a carregou
//! (`com(categoria)`), e a coluna (`categoria_id`) é outro campo, que sempre
//! está lá. A relação não se atribui nem entra no literal.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::ast::{CampoDeModelo, Modelo, Modificador};

/// Os metadados de um modelo, para o banco (T149–T153).
#[derive(Debug, Clone, PartialEq)]
pub struct MetaModelo {
    pub nome: String,
    pub tabela: String,
    /// As colunas, na ordem da tabela: `id`, depois os campos na ordem em
    /// que foram escritos, com a coluna de cada "pertence a" no lugar dele.
    pub colunas: Vec<Coluna>,
    pub relacoes: Vec<RelacaoDeModelo>,
}

impl MetaModelo {
    pub fn coluna(&self, campo: &str) -> Option<&Coluna> {
        self.colunas.iter().find(|c| c.campo == campo)
    }

    /// O campo é `privado`: fica fora do JSON e do navegador.
    pub fn privado(&self, campo: &str) -> bool {
        self.coluna(campo).is_some_and(|c| c.privado)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Coluna {
    /// O campo do record, que é também o nome da coluna (`categoria_id`
    /// para a de um "pertence a").
    pub campo: String,
    pub tipo: TipoDeColuna,
    pub nulo: bool,
    pub unico: bool,
    pub indice: bool,
    pub privado: bool,
    pub automatico: bool,
    pub padrao: Option<ast::Literal>,
    /// A chave estrangeira, na coluna de um "pertence a".
    pub referencia: Option<AlvoDeModelo>,
}

/// O modelo do outro lado de uma relação. `modulo` é o nome real do módulo
/// de outro arquivo, ou `None` para este.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AlvoDeModelo {
    pub modulo: Option<String>,
    pub nome: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TipoDeColuna {
    Id,
    Inteiro,
    Float,
    Decimal { casas: i64 },
    /// `maximo` vem do `tamanho a..b`.
    Texto { maximo: Option<i64> },
    Booleano,
    Data,
    DataHora,
    /// Um enum sem dados, guardado pelo nome da variante.
    Enum { nome: String, variantes: Vec<String> },
}

#[derive(Debug, Clone, PartialEq)]
pub enum RelacaoDeModelo {
    /// `categoria: Categoria`: a coluna `categoria_id` daqui.
    PertenceA {
        campo: String,
        coluna: String,
        alvo: AlvoDeModelo,
        opcional: bool,
    },
    /// `gastos: {Gasto}`, o inverso de um "pertence a" de lá.
    TemMuitos {
        campo: String,
        alvo: AlvoDeModelo,
        coluna_de_la: String,
    },
    /// `{X}` dos dois lados, sem "pertence a": a tabela de ligação.
    MuitosParaMuitos {
        campo: String,
        alvo: AlvoDeModelo,
        tabela_de_ligacao: String,
        coluna_daqui: String,
        coluna_de_la: String,
    },
}

impl RelacaoDeModelo {
    pub fn campo(&self) -> &str {
        match self {
            RelacaoDeModelo::PertenceA { campo, .. }
            | RelacaoDeModelo::TemMuitos { campo, .. }
            | RelacaoDeModelo::MuitosParaMuitos { campo, .. } => campo,
        }
    }
}

/// `ItemDoPedido` → `item_do_pedido`: o nome padrão da tabela. Singular,
/// porque plural em português não sai de regra.
pub fn snake_case(nome: &str) -> String {
    let mut saida = String::new();
    let mut anterior_minuscula = false;
    for c in nome.chars() {
        if c.is_ascii_uppercase() {
            if anterior_minuscula {
                saida.push('_');
            }
            saida.push(c.to_ascii_lowercase());
            anterior_minuscula = false;
        } else {
            saida.push(c);
            anterior_minuscula = c.is_ascii_lowercase() || c.is_ascii_digit();
        }
    }
    saida
}

/// A relação que um alvo de atribuição atravessa (T148): `g.categoria` ou
/// `g.categoria.nome`. Devolve o modelo e o campo da relação.
pub(super) fn relacao_no_caminho(exp: &TypedExp) -> Option<(String, String)> {
    match &exp.kind {
        TypedExpKind::LeRelacao { modelo, campo, .. } => Some((modelo.clone(), campo.clone())),
        TypedExpKind::Field { base, .. } | TypedExpKind::Index { base, .. } => {
            relacao_no_caminho(base)
        }
        _ => None,
    }
}

/// Como um campo de modelo foi classificado na expansão.
enum Classe {
    Coluna,
    /// `categoria: Categoria` ou `categoria: Categoria?`.
    PertenceA { opcional: bool },
    /// `gastos: {Gasto}`.
    Muitos,
}

/// Os modelos que o programa enxerga pelo nome escrito no tipo: os deste
/// arquivo e, por apelido de import, os dos módulos importados.
struct Visiveis {
    locais: HashSet<String>,
    importados: HashMap<String, HashSet<String>>,
}

impl Visiveis {
    fn de(program: &Program, exports: &Exportacoes) -> Visiveis {
        let locais = program
            .iter()
            .filter_map(|t| match t {
                TopLevel::TopLevelModelo(m) => Some(m.nome.clone()),
                _ => None,
            })
            .collect();
        let mut importados = HashMap::new();
        for t in program {
            if let TopLevel::TopLevelImport { localname, modname, .. } = t
                && let Some(exportado) = exports.get(modname)
            {
                importados.insert(localname.clone(), exportado.modelos.keys().cloned().collect());
            }
        }
        Visiveis { locais, importados }
    }

    /// O tipo escrito nomeia um modelo?
    fn e_modelo(&self, ty: &ast::Type) -> bool {
        match ty {
            ast::Type::TypeName { name, .. } => self.locais.contains(name),
            ast::Type::TypeQualName { module, name, .. } => {
                self.importados.get(module).is_some_and(|ms| ms.contains(name))
            }
            _ => false,
        }
    }

    fn classe(&self, ty: &ast::Type) -> Classe {
        match ty {
            t if self.e_modelo(t) => Classe::PertenceA { opcional: false },
            ast::Type::TypeOption { basetype, .. } if self.e_modelo(basetype) => {
                Classe::PertenceA { opcional: true }
            }
            ast::Type::TypeArray { subtype, .. } if self.e_modelo(subtype) => Classe::Muitos,
            _ => Classe::Coluna,
        }
    }
}

fn loc_do_tipo(ty: &ast::Type) -> Loc {
    match ty {
        ast::Type::TypeNil { loc }
        | ast::Type::TypeBoolean { loc }
        | ast::Type::TypeInteger { loc }
        | ast::Type::TypeFloat { loc }
        | ast::Type::TypeString { loc }
        | ast::Type::TypeValue { loc }
        | ast::Type::TypeQualName { loc, .. }
        | ast::Type::TypeName { loc, .. }
        | ast::Type::TypeArray { loc, .. }
        | ast::Type::TypeMap { loc, .. }
        | ast::Type::TypeFunction { loc, .. }
        | ast::Type::TypeOption { loc, .. }
        | ast::Type::TypeRelacao { loc, .. } => *loc,
    }
}

/// Põe o `record` de cada `modelo` antes dele. Os erros que só a expansão
/// vê (`id` declarado, coluna de relação repetida, regra numa relação) vão
/// para o checker.
pub(super) fn expande(program: &Program, exports: &Exportacoes) -> (Program, Vec<(Loc, String)>) {
    if !program.iter().any(|t| matches!(t, TopLevel::TopLevelModelo(_))) {
        return (program.clone(), Vec::new());
    }
    let visiveis = Visiveis::de(program, exports);
    let mut erros = Vec::new();
    let mut saida = Vec::with_capacity(program.len() + 4);
    for t in program {
        if let TopLevel::TopLevelModelo(m) = t {
            saida.push(record_do_modelo(m, &visiveis, &mut erros));
        }
        saida.push(t.clone());
    }
    (saida, erros)
}

fn record_do_modelo(m: &Modelo, visiveis: &Visiveis, erros: &mut Vec<(Loc, String)>) -> TopLevel {
    let mut fields = vec![Decl {
        loc: m.loc,
        name: "id".to_string(),
        r#type: Some(ast::Type::TypeInteger { loc: m.loc }),
        option: false,
    }];
    let mut regras = vec![vec![ast::Regra::Padrao {
        loc: m.loc,
        valor: ast::Literal::Integer(0),
    }]];
    // As colunas das relações, para recusar um campo escrito com o mesmo
    // nome.
    let colunas_de_relacao: HashSet<String> = m
        .campos
        .iter()
        .filter(|c| matches!(c.decl.r#type.as_ref().map(|t| visiveis.classe(t)), Some(Classe::PertenceA { .. })))
        .map(|c| format!("{}_id", c.decl.name))
        .collect();
    for campo in &m.campos {
        let decl = &campo.decl;
        if decl.name == "id" {
            erros.push((
                decl.loc,
                format!(
                    "o modelo '{}' já tem `id: integer`, a chave que o banco gera; não o declare.",
                    m.nome
                ),
            ));
            continue;
        }
        if colunas_de_relacao.contains(&decl.name) {
            let relacao = decl.name.trim_end_matches("_id");
            erros.push((
                decl.loc,
                format!(
                    "'{}' é a coluna da relação '{relacao}' de '{}', criada por ela; não a declare.",
                    decl.name, m.nome
                ),
            ));
            continue;
        }
        let ty = decl.r#type.clone().expect("o parser exige o tipo do campo de modelo");
        match visiveis.classe(&ty) {
            Classe::Coluna => {
                fields.push(decl.clone());
                regras.push(campo.regras.clone());
            }
            classe => {
                if let Some(regra) = campo.regras.first() {
                    erros.push((
                        regra.loc(),
                        format!(
                            "'{}' é uma relação de '{}', e relação não tem regra de validação.",
                            decl.name, m.nome
                        ),
                    ));
                }
                let loc = loc_do_tipo(&ty);
                if let Classe::PertenceA { opcional } = classe {
                    let inteiro = ast::Type::TypeInteger { loc };
                    fields.push(Decl {
                        loc: decl.loc,
                        name: format!("{}_id", decl.name),
                        r#type: Some(if opcional {
                            ast::Type::TypeOption { loc, basetype: Box::new(inteiro) }
                        } else {
                            inteiro
                        }),
                        option: false,
                    });
                    regras.push(Vec::new());
                }
                fields.push(Decl {
                    loc: decl.loc,
                    name: decl.name.clone(),
                    r#type: Some(ast::Type::TypeRelacao { loc, basetype: Box::new(ty) }),
                    option: false,
                });
                regras.push(Vec::new());
            }
        }
    }
    TopLevel::TopLevelRecord {
        loc: m.loc,
        name: m.nome.clone(),
        fields,
        regras,
    }
}

/// O que se sabe de um modelo deste módulo antes de resolver o "tem
/// muitos", que depende do outro lado.
struct Previo {
    meta: MetaModelo,
    /// Os campos `{X}` do modelo.
    muitos: Vec<Muitos>,
}

/// Um campo `{X}` antes de saber se é "tem muitos" ou "muitos para muitos".
struct Muitos {
    campo: String,
    alvo: AlvoDeModelo,
    por: Option<(String, Loc)>,
    loc: Loc,
}

impl Checker {
    /// O modelo do record `nome`, deste módulo ou de um importado.
    pub(super) fn modelo_do_record(&self, nome: &str) -> Option<&MetaModelo> {
        self.modelos
            .get(nome)
            .or_else(|| self.exports.values().find_map(|m| m.modelos.get(nome)))
    }

    /// Por que `ty` não pode vir de fora (T148): ele é ou contém um modelo.
    /// O dado do cliente chega num record declarado, e o programa monta o
    /// modelo com ele: nunca há atribuição em massa de `id`, `automatico` ou
    /// `privado`.
    pub(super) fn motivo_modelo_de_fora(&self, ty: &Type) -> Option<String> {
        self.modelo_dentro(ty, &mut HashSet::new()).map(|m| {
            format!(
                "'{m}' é um modelo, e dado de fora chega num record declarado com os campos \
                 que podem vir (sem `id`, `automatico` nem `privado`); monte o modelo com ele"
            )
        })
    }

    pub(super) fn modelo_dentro(&self, ty: &Type, vistos: &mut HashSet<String>) -> Option<String> {
        match ty {
            Type::Record { name, fields } => {
                if self.modelo_do_record(name).is_some() {
                    return Some(name.clone());
                }
                if !vistos.insert(name.clone()) {
                    return None;
                }
                self.campos_do_record(name, fields)
                    .iter()
                    .find_map(|(_, t)| self.modelo_dentro(t, vistos))
            }
            Type::Array { elem: t } | Type::Option { base: t } | Type::Relacao { base: t } => {
                self.modelo_dentro(t, vistos)
            }
            Type::Map { keys, values } => self
                .modelo_dentro(keys, vistos)
                .or_else(|| self.modelo_dentro(values, vistos)),
            _ => None,
        }
    }

    /// O alvo de uma relação, como o tipo resolvido o nomeia.
    fn alvo_de(&self, ty: &Type) -> Option<AlvoDeModelo> {
        let Type::Record { name, .. } = ty else {
            return None;
        };
        if self.modelos_declarados.contains(name) {
            return Some(AlvoDeModelo { modulo: None, nome: name.clone() });
        }
        self.exports
            .iter()
            .find(|(_, m)| m.modelos.contains_key(name))
            .map(|(modulo, _)| AlvoDeModelo { modulo: Some(modulo.clone()), nome: name.clone() })
    }

    /// Os metadados de cada modelo do módulo (T148): os tipos de coluna, os
    /// modificadores e as relações, com o "tem muitos" resolvido contra o
    /// outro lado. Roda depois de `collect_records`.
    pub(super) fn conferir_modelos(&mut self, program: &Program) {
        let modelos: Vec<&Modelo> = program
            .iter()
            .filter_map(|t| match t {
                TopLevel::TopLevelModelo(m) => Some(m),
                _ => None,
            })
            .collect();
        if modelos.is_empty() {
            return;
        }
        self.modelos_declarados = modelos.iter().map(|m| m.nome.clone()).collect();
        let mut previos: Vec<Previo> = Vec::new();
        let mut tabelas: HashMap<String, String> = HashMap::new();
        for m in &modelos {
            let Some(Type::Record { fields, .. }) = self.records.get(&m.nome).cloned() else {
                // O record não resolveu: o erro já foi dado.
                continue;
            };
            let Some(previo) = self.previo_do_modelo(m, &fields) else {
                continue;
            };
            if let Some(outro) = tabelas.insert(previo.meta.tabela.clone(), m.nome.clone()) {
                let loc = m.tabela.as_ref().map_or(m.loc, |(_, l)| *l);
                self.error(
                    loc,
                    format!(
                        "a tabela '{}' já é do modelo '{outro}'; use `tabela \"outro_nome\"`.",
                        previo.meta.tabela
                    ),
                );
            }
            previos.push(previo);
        }
        // O "tem muitos" e o "muitos para muitos", agora que os dois lados
        // são conhecidos.
        let resolvidas: Vec<Vec<RelacaoDeModelo>> = previos
            .iter()
            .map(|p| self.resolve_muitos(p, &previos))
            .collect();
        for (mut previo, extras) in previos.into_iter().zip(resolvidas) {
            previo.meta.relacoes.extend(extras);
            self.modelos.insert(previo.meta.nome.clone(), previo.meta);
        }
    }

    fn previo_do_modelo(&mut self, m: &Modelo, fields: &[(String, Type)]) -> Option<Previo> {
        let tabela = match &m.tabela {
            Some((t, loc)) => {
                let valido = t.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
                    && t.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
                if !valido {
                    self.error(
                        *loc,
                        format!(
                            "'{t}' não serve de nome de tabela: use letras minúsculas, dígitos e \
                             '_', começando por letra."
                        ),
                    );
                    return None;
                }
                t.clone()
            }
            None => snake_case(&m.nome),
        };
        let mut meta = MetaModelo {
            nome: m.nome.clone(),
            tabela,
            colunas: vec![Coluna {
                campo: "id".to_string(),
                tipo: TipoDeColuna::Id,
                nulo: false,
                unico: true,
                indice: false,
                privado: false,
                automatico: true,
                padrao: None,
                referencia: None,
            }],
            relacoes: Vec::new(),
        };
        let mut muitos = Vec::new();
        let tipo_do_campo =
            |nome: &str| fields.iter().find(|(n, _)| n == nome).map(|(_, t)| t.clone());
        for campo in &m.campos {
            let nome = &campo.decl.name;
            let Some(ty) = tipo_do_campo(nome) else {
                // `id` ou coluna de relação declarados: já recusados.
                continue;
            };
            let mods = self.conferir_modificadores(m, campo);
            let tem = |nome: &str| mods.iter().any(|x| x.nome() == nome);
            if let Some((_, loc)) = &campo.por
                && !matches!(&ty, Type::Relacao { base } if matches!(**base, Type::Array { .. }))
            {
                self.error(
                    *loc,
                    format!(
                        "`por` só vale num campo `{{Modelo}}` (tem muitos), e '{nome}' não é um."
                    ),
                );
            }
            match &ty {
                Type::Relacao { base } => {
                    let (alvo_ty, opcional, e_muitos) = match &**base {
                        Type::Option { base } => ((**base).clone(), true, false),
                        Type::Array { elem } => ((**elem).clone(), false, true),
                        outro => (outro.clone(), false, false),
                    };
                    let Some(alvo) = self.alvo_de(&alvo_ty) else {
                        continue;
                    };
                    for x in &mods {
                        let vale = !e_muitos && matches!(x, Modificador::Unico(_) | Modificador::Indice(_));
                        if !vale {
                            self.error(
                                x.loc(),
                                format!(
                                    "'{}' não vale na relação '{nome}' de '{}'{}.",
                                    x.nome(),
                                    m.nome,
                                    if e_muitos { "" } else { " (só `unico` e `indice`, na coluna dela)" }
                                ),
                            );
                        }
                    }
                    if e_muitos {
                        muitos.push(Muitos {
                            campo: nome.clone(),
                            alvo,
                            por: campo.por.clone(),
                            loc: campo.decl.loc,
                        });
                        continue;
                    }
                    let coluna = format!("{nome}_id");
                    meta.colunas.push(Coluna {
                        campo: coluna.clone(),
                        tipo: TipoDeColuna::Inteiro,
                        nulo: opcional,
                        unico: tem("unico"),
                        // A chave estrangeira sempre tem índice: o Postgres
                        // não o cria sozinho, e toda consulta com `com` o usa.
                        indice: true,
                        privado: false,
                        automatico: false,
                        padrao: None,
                        referencia: Some(alvo.clone()),
                    });
                    meta.relacoes.push(RelacaoDeModelo::PertenceA {
                        campo: nome.clone(),
                        coluna,
                        alvo,
                        opcional,
                    });
                }
                _ => {
                    let nulo = matches!(ty, Type::Option { .. });
                    let base = match &ty {
                        Type::Option { base } => (**base).clone(),
                        t => t.clone(),
                    };
                    // O enum dentro do record é o marcador sem variantes:
                    // as de verdade estão na tabela.
                    let base = match base {
                        Type::Sum { name, .. } => self
                            .tipo_nominal_completo(&name)
                            .unwrap_or(Type::Sum { name, variants: Vec::new() }),
                        outro => outro,
                    };
                    let tamanho = campo.regras.iter().find_map(|r| match r {
                        ast::Regra::Tamanho { max, .. } => Some(*max),
                        _ => None,
                    });
                    let casas = mods.iter().find_map(|x| match x {
                        Modificador::Casas { casas, .. } => Some(*casas),
                        _ => None,
                    });
                    let tipo = match &base {
                        Type::Integer => TipoDeColuna::Inteiro,
                        Type::Float => TipoDeColuna::Float,
                        Type::Decimal => TipoDeColuna::Decimal { casas: casas.unwrap_or(2) },
                        Type::String => TipoDeColuna::Texto { maximo: tamanho },
                        Type::Boolean => TipoDeColuna::Booleano,
                        Type::Data => TipoDeColuna::Data,
                        Type::DataHora => TipoDeColuna::DataHora,
                        Type::Sum { name, variants } if variants.iter().all(|(_, d)| d.is_empty()) => {
                            TipoDeColuna::Enum {
                                nome: name.clone(),
                                variantes: variants.iter().map(|(v, _)| v.clone()).collect(),
                            }
                        }
                        outro => {
                            let motivo = match outro {
                                Type::Sum { .. } => format!(
                                    "o enum '{}' tem variante com dados, e a coluna guarda só o \
                                     nome da variante",
                                    type_name(outro)
                                ),
                                Type::Record { name, .. } => format!(
                                    "'{name}' é um record, e não um modelo: declare-o como \
                                     `modelo` para ter uma relação"
                                ),
                                _ => format!("{} não cabe numa coluna", type_name(&ty)),
                            };
                            self.error(
                                campo.decl.loc,
                                format!(
                                    "o campo '{nome}' de '{}': {motivo}. Uma coluna é integer, \
                                     float, decimal, string, boolean, data, data_hora ou enum sem \
                                     dados (ou o opcional de um deles); `Modelo` e `{{Modelo}}` \
                                     são relações.",
                                    m.nome
                                ),
                            );
                            continue;
                        }
                    };
                    for x in &mods {
                        let erro = match x {
                            Modificador::Casas { .. } if base != Type::Decimal => Some(format!(
                                "'casas' vale para decimal, e o campo '{nome}' de '{}' é {}.",
                                m.nome,
                                type_name(&ty)
                            )),
                            Modificador::Casas { casas, .. } if !(0..=18).contains(casas) => Some(
                                format!("'casas {casas}' no campo '{nome}': de 0 a 18 casas."),
                            ),
                            // T153: o MySQL não indexa texto sem tamanho, e o
                            // índice de um VARCHAR vai até 3072 bytes.
                            Modificador::Unico(_) | Modificador::Indice(_) => match &tipo {
                                TipoDeColuna::Texto { maximo: None } => Some(format!(
                                    "'{}' no campo '{nome}' de '{}': o índice de um texto precisa de \
                                     limite (o MySQL não indexa texto sem tamanho). Dê um \
                                     `tamanho a..b` ao campo, até 768.",
                                    x.nome(),
                                    m.nome
                                )),
                                TipoDeColuna::Texto { maximo: Some(n) } if *n > 768 => Some(format!(
                                    "'{}' no campo '{nome}' de '{}': num índice, o texto vai até 768 \
                                     caracteres, e o `tamanho` deste vai até {n}.",
                                    x.nome(),
                                    m.nome
                                )),
                                _ => None,
                            },
                            Modificador::Automatico(_)
                                if !matches!(base, Type::Data | Type::DataHora) =>
                            {
                                Some(format!(
                                    "'automatico' vale para data e data_hora (o momento em que o \
                                     registro é criado), e o campo '{nome}' de '{}' é {}.",
                                    m.nome,
                                    type_name(&ty)
                                ))
                            }
                            _ => None,
                        };
                        if let Some(erro) = erro {
                            self.error(x.loc(), erro);
                        }
                    }
                    meta.colunas.push(Coluna {
                        campo: nome.clone(),
                        tipo,
                        nulo,
                        unico: tem("unico"),
                        indice: tem("indice"),
                        privado: tem("privado"),
                        automatico: tem("automatico"),
                        padrao: crate::regras::padrao(&campo.regras).cloned(),
                        referencia: None,
                    });
                }
            }
        }
        Some(Previo { meta, muitos })
    }

    /// Os modificadores do campo, sem os repetidos (que são erro).
    fn conferir_modificadores(&mut self, m: &Modelo, campo: &CampoDeModelo) -> Vec<Modificador> {
        let mut vistos = HashSet::new();
        let mut saida = Vec::new();
        for x in &campo.modificadores {
            if !vistos.insert(x.nome()) {
                self.error(
                    x.loc(),
                    format!(
                        "o modificador '{}' aparece duas vezes no campo '{}' de '{}'.",
                        x.nome(),
                        campo.decl.name,
                        m.nome
                    ),
                );
                continue;
            }
            saida.push(x.clone());
        }
        saida
    }

    fn resolve_muitos(&mut self, previo: &Previo, previos: &[Previo]) -> Vec<RelacaoDeModelo> {
        let daqui = AlvoDeModelo { modulo: None, nome: previo.meta.nome.clone() };
        let mut saida = Vec::new();
        for Muitos { campo, alvo, por, loc } in &previo.muitos {
            let onde = format!("'{campo}: {{{}}}' de '{}'", alvo.nome, previo.meta.nome);
            // O outro lado de um "tem muitos" aponta para cá, e um módulo
            // importado não pode apontar para quem o importa (o grafo de
            // módulos é acíclico).
            let Some(outro) = previos.iter().find(|p| alvo.modulo.is_none() && p.meta.nome == alvo.nome)
            else {
                self.error(
                    *loc,
                    format!(
                        "{onde}: o outro lado de um `{{Modelo}}` precisa estar no mesmo módulo, \
                         porque ele aponta de volta para '{}'.",
                        previo.meta.nome
                    ),
                );
                continue;
            };
            let pertence: Vec<(&str, &str)> = outro
                .meta
                .relacoes
                .iter()
                .filter_map(|r| match r {
                    RelacaoDeModelo::PertenceA { campo, coluna, alvo, .. } if *alvo == daqui => {
                        Some((campo.as_str(), coluna.as_str()))
                    }
                    _ => None,
                })
                .collect();
            let escolhido = match (por, pertence.as_slice()) {
                (Some((nome, loc_por)), _) => match pertence.iter().find(|(c, _)| c == nome) {
                    Some(par) => Some(*par),
                    None => {
                        self.error(
                            *loc_por,
                            format!(
                                "{onde}: '{}' não tem o campo '{nome}: {}' para `por {nome}`.",
                                outro.meta.nome, previo.meta.nome
                            ),
                        );
                        continue;
                    }
                },
                (None, [um]) => Some(*um),
                (None, []) => None,
                (None, varios) => {
                    let nomes: Vec<&str> = varios.iter().map(|(c, _)| *c).collect();
                    self.error(
                        *loc,
                        format!(
                            "{onde} é ambíguo: '{}' pertence a '{}' por {}. Diga qual com \
                             `por campo`.",
                            outro.meta.nome,
                            previo.meta.nome,
                            nomes.join(" e ")
                        ),
                    );
                    continue;
                }
            };
            if let Some((_, coluna)) = escolhido {
                saida.push(RelacaoDeModelo::TemMuitos {
                    campo: campo.clone(),
                    alvo: alvo.clone(),
                    coluna_de_la: coluna.to_string(),
                });
                continue;
            }
            let volta = outro.muitos.iter().any(|m| m.alvo == daqui);
            if !volta {
                self.error(
                    *loc,
                    format!(
                        "{onde} não tem o outro lado: '{}' precisa de um campo '{}' (pertence a) \
                         ou '{{{}}}' (muitos para muitos).",
                        outro.meta.nome, previo.meta.nome, previo.meta.nome
                    ),
                );
                continue;
            }
            if outro.meta.nome == previo.meta.nome {
                self.error(
                    *loc,
                    format!(
                        "{onde}: muitos para muitos de um modelo com ele mesmo ainda não existe; \
                         declare um modelo de ligação com dois `pertence a`."
                    ),
                );
                continue;
            }
            let (a, b) = (&previo.meta.tabela, &outro.meta.tabela);
            let tabela_de_ligacao = if a < b { format!("{a}_{b}") } else { format!("{b}_{a}") };
            saida.push(RelacaoDeModelo::MuitosParaMuitos {
                campo: campo.clone(),
                alvo: alvo.clone(),
                tabela_de_ligacao,
                coluna_daqui: format!("{a}_id"),
                coluna_de_la: format!("{b}_id"),
            });
        }
        saida
    }
}
