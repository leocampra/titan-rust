//! A fatia do cliente (T139): o que o navegador precisa para montar os
//! componentes de um servidor.
//!
//! Um programa com `rotas` é um servidor, e boa parte dele (controladores,
//! middlewares, o acesso ao banco) só existe no Rust. O navegador recebe só
//! o que é alcançável a partir dos componentes que ele monta (as telas, e na
//! T140 as ilhas):
//!
//! - de cada componente, os métodos da instância (`novo`, as funções que os
//!   eventos chamam, `titan_visao`) e a função `titan_render_<nome>`, que um
//!   template chama para desenhar outro componente;
//! - o que esses corpos chamam, de qualquer módulo, e as variáveis de módulo
//!   que leem, seguindo as chamadas até o fim;
//! - os records e enums dos módulos que entram, salvo os que guardam um
//!   valor opaco de capability (uma `web.Requisicao`, por exemplo), que não
//!   existe no navegador. O `web.Arquivo` existe (T175): é o arquivo
//!   escolhido num formulário.
//!
//! As `rotas` e as funções que nenhum componente alcança ficam de fora: o
//! código do controlador **não vai** para o navegador. Se algo alcançável
//! usar o que não existe lá (`web`, `io`, `foreign function`), o gerador JS
//! recusa com a mensagem de sempre, que diz o que é.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use crate::checker::{Callee, TypedProgram, TypedTopLevel};
use crate::types::Type;

/// Um componente que o navegador monta: `modulo` é o nome real do módulo
/// (o do grafo), e `componente`, o nome do record das props. Com
/// `componente` vazio (T164), só o módulo entra, com os records e enums
/// dele: o record de um formulário, que o `formulario.js` decodifica e
/// valida.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Raiz {
    pub modulo: String,
    pub componente: String,
}

/// Um módulo do programa, como a fatia o vê.
pub struct ModuloDaFatia<'a> {
    pub nome: &'a str,
    pub programa: &'a TypedProgram,
    /// Os módulos de usuário que ele importa.
    pub dependencias: &'a [String],
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Item {
    Funcao(String, String),
    Metodo(String, String, String),
    Var(String, String),
}

/// Os módulos da fatia, na ordem de `modulos`: o índice e o programa só com
/// o que o navegador precisa.
pub fn fatiar(modulos: &[ModuloDaFatia<'_>], raizes: &[Raiz]) -> Vec<(usize, TypedProgram)> {
    let indice: HashMap<&str, usize> = modulos.iter().enumerate().map(|(i, m)| (m.nome, i)).collect();
    // O módulo que declara cada record (o primeiro na ordem, como no
    // backend), para achar o dono de `R.f()` e `r:f()`.
    let mut origem_do_record: HashMap<&str, &str> = HashMap::new();
    for m in modulos {
        for top in m.programa {
            if let TypedTopLevel::Record { name, .. } | TypedTopLevel::Enum { name, .. } = top {
                origem_do_record.entry(name.as_str()).or_insert(m.nome);
            }
        }
    }

    // Os módulos que entram: os das raízes e o que eles importam.
    let mut entram: BTreeSet<usize> = BTreeSet::new();
    let mut fila: VecDeque<usize> = raizes.iter().filter_map(|r| indice.get(r.modulo.as_str()).copied()).collect();
    while let Some(i) = fila.pop_front() {
        if entram.insert(i) {
            fila.extend(modulos[i].dependencias.iter().filter_map(|d| indice.get(d.as_str()).copied()));
        }
    }

    // O que é alcançável a partir das raízes.
    let mut alcancados: HashSet<Item> = HashSet::new();
    let mut pendentes: Vec<Item> = Vec::new();
    for raiz in raizes {
        let Some(&i) = indice.get(raiz.modulo.as_str()) else {
            continue;
        };
        if raiz.componente.is_empty() {
            continue;
        }
        let instancia = crate::ast::Componente::nome_da_instancia(&raiz.componente);
        pendentes.push(Item::Funcao(raiz.modulo.clone(), crate::ast::Componente::nome_do_render(&raiz.componente)));
        for top in modulos[i].programa {
            if let TypedTopLevel::Method { record, name, .. } = top
                && *record == instancia
            {
                pendentes.push(Item::Metodo(raiz.modulo.clone(), record.clone(), name.clone()));
            }
        }
    }
    while let Some(item) = pendentes.pop() {
        if !alcancados.insert(item.clone()) {
            continue;
        }
        let (modulo, (chamadas, vars)) = match &item {
            Item::Funcao(m, nome) => (m, corpo_da_funcao(modulos, &indice, m, nome)),
            Item::Metodo(m, record, nome) => (m, corpo_do_metodo(modulos, &indice, m, record, nome)),
            Item::Var(m, nome) => (m, valor_da_var(modulos, &indice, m, nome)),
        };
        for chamada in chamadas {
            let alvo = match chamada {
                Callee::Direct(nome) | Callee::Foreign(nome) => Item::Funcao(modulo.clone(), nome.clone()),
                Callee::Module { module, name } if indice.contains_key(module.as_str()) => {
                    Item::Funcao(module.clone(), name.clone())
                }
                Callee::RecordMethod { record, name, .. } | Callee::Static { record, name } => {
                    let Some(dono) = origem_do_record.get(record.as_str()) else {
                        continue;
                    };
                    Item::Metodo(dono.to_string(), record.clone(), name.clone())
                }
                // Capability: o gerador JS confere se ela existe no navegador.
                Callee::Module { .. } | Callee::Method { .. } => continue,
            };
            pendentes.push(alvo);
        }
        for var in vars {
            pendentes.push(Item::Var(modulo.clone(), var.to_string()));
        }
    }

    entram
        .into_iter()
        .map(|i| {
            let m = &modulos[i];
            let nome = m.nome.to_string();
            let programa = m
                .programa
                .iter()
                .filter(|top| match top {
                    TypedTopLevel::Record { fields, .. } => fields.iter().all(|(_, t)| existe_no_navegador(t)),
                    TypedTopLevel::Enum { variants, .. } => {
                        variants.iter().flat_map(|(_, ts)| ts).all(existe_no_navegador)
                    }
                    TypedTopLevel::Func { name, .. } | TypedTopLevel::ForeignFunc { name, .. } => {
                        alcancados.contains(&Item::Funcao(nome.clone(), name.clone()))
                    }
                    TypedTopLevel::Method { record, name, .. } => {
                        alcancados.contains(&Item::Metodo(nome.clone(), record.clone(), name.clone()))
                    }
                    TypedTopLevel::Var { name, .. } => alcancados.contains(&Item::Var(nome.clone(), name.clone())),
                    TypedTopLevel::Rotas { .. } | TypedTopLevel::Tarefas { .. } => false,
                    // Os metadados não viram código, mas dizem ao gerador
                    // quais campos são `privado` (T148): as props da ilha os
                    // aceitam ausentes.
                    TypedTopLevel::Modelo { .. } => true,
                })
                .cloned()
                .collect();
            (i, programa)
        })
        .collect()
}

/// Um tipo que o navegador sabe representar: sem valor opaco de capability
/// nem função.
fn existe_no_navegador(ty: &Type) -> bool {
    match ty {
        // T175: o record de um formulário com arquivo, que o `formulario.js`
        // monta do `<input type="file">` para validar antes de enviar.
        t if crate::regras::e_arquivo(t) => true,
        Type::Opaque { .. } | Type::Function { .. } | Type::Invalid => false,
        // T177: o de uma capability do servidor (`email.Mensagem`).
        Type::Record { name, .. } if crate::capabilities::record_pelo_nome(name).is_some() => false,
        Type::Array { elem } => existe_no_navegador(elem),
        Type::Option { base } | Type::Relacao { base } => existe_no_navegador(base),
        Type::Map { keys, values } => existe_no_navegador(keys) && existe_no_navegador(values),
        _ => true,
    }
}

type Referencias<'a> = (Vec<&'a Callee>, Vec<&'a str>);

fn programa_de<'a>(modulos: &[ModuloDaFatia<'a>], indice: &HashMap<&str, usize>, m: &str) -> Option<&'a TypedProgram> {
    indice.get(m).map(|&i| modulos[i].programa)
}

fn corpo_da_funcao<'a>(
    modulos: &[ModuloDaFatia<'a>],
    indice: &HashMap<&str, usize>,
    m: &str,
    nome: &str,
) -> Referencias<'a> {
    programa_de(modulos, indice, m)
        .into_iter()
        .flatten()
        .find_map(|top| match top {
            TypedTopLevel::Func { name, body, .. } if name == nome => {
                Some(crate::efeitos::referencias_do_stat(body))
            }
            _ => None,
        })
        .unwrap_or_default()
}

fn corpo_do_metodo<'a>(
    modulos: &[ModuloDaFatia<'a>],
    indice: &HashMap<&str, usize>,
    m: &str,
    record: &str,
    nome: &str,
) -> Referencias<'a> {
    programa_de(modulos, indice, m)
        .into_iter()
        .flatten()
        .find_map(|top| match top {
            TypedTopLevel::Method { record: r, name, body, .. } if r == record && name == nome => {
                Some(crate::efeitos::referencias_do_stat(body))
            }
            _ => None,
        })
        .unwrap_or_default()
}

fn valor_da_var<'a>(modulos: &[ModuloDaFatia<'a>], indice: &HashMap<&str, usize>, m: &str, nome: &str) -> Referencias<'a> {
    programa_de(modulos, indice, m)
        .into_iter()
        .flatten()
        .find_map(|top| match top {
            TypedTopLevel::Var { name, value, .. } if name == nome => Some(crate::efeitos::referencias_da_exp(value)),
            _ => None,
        })
        .unwrap_or_default()
}
