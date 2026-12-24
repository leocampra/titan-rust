//! O que o programa declara, para os geradores da CLI (T190): os modelos com
//! os campos, os nomes de tipo já usados, a moldura das páginas e quem é o
//! usuário das requisições. Sai da árvore, sem checar o programa.

use std::collections::BTreeSet;

use crate::admin::{Lido, Modelo, Nome, Programa};
use crate::ast::{ItemDeRota, TopLevel, Type};

#[derive(Debug, Default)]
pub struct Inventario {
    pub modelos: Vec<Modelo>,
    /// Os nomes de record, enum, modelo e componente, que são únicos no
    /// programa.
    pub tipos: BTreeSet<String>,
    /// Os módulos com um `componente Moldura` que só pede o `titulo`: o que
    /// cerca as páginas do programa.
    pub molduras: Vec<String>,
    /// O tipo que o `usuario -> f` das rotas devolve.
    pub usuario: Option<Nome>,
}

/// O que o programa pede do lugar em que roda (T194): é daqui que saem as
/// variáveis, os volumes e os serviços da implantação.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Necessidades {
    pub nome: String,
    /// Tem `rotas`: é um servidor.
    pub servidor: bool,
    /// Tem `rotas api`, e com elas o `/docs`.
    pub api: bool,
    pub banco: bool,
    /// Os drivers do build; vazia, só o SQLite.
    pub bancos: Vec<String>,
    pub sementes: bool,
    pub arquivos: bool,
    pub email: bool,
    /// Chama `web.url`: precisa do endereço público.
    pub url: bool,
    /// Guarda sessão ou assina tokens: precisa do `TITAN_SEGREDO`.
    pub segredo: bool,
    /// Tem tarefa com hora marcada (`todo_dia`), que depende do fuso.
    pub hora_marcada: bool,
    pub oidc: Vec<crate::manifesto::ProvedorOidc>,
}

impl Inventario {
    pub fn modelo(&self, modulo: &str, nome: &str) -> Option<&Modelo> {
        self.modelos.iter().find(|m| m.nome.0 == modulo && m.nome.1 == nome)
    }
}

/// `modulos` são todos os do programa, e `principal` é o índice do principal.
pub fn le(modulos: &[Lido<'_>], principal: usize) -> Inventario {
    let programa = Programa::novo(modulos);
    let mut inventario = Inventario::default();
    for (modulo, arvore) in modulos {
        for top in *arvore {
            match top {
                TopLevel::TopLevelModelo(m) => {
                    inventario.tipos.insert(m.nome.clone());
                    inventario.modelos.push(programa.le(modulo, m));
                }
                // O record de um componente tem o nome dele.
                TopLevel::TopLevelRecord { name, .. } | TopLevel::TopLevelEnum { name, .. } => {
                    inventario.tipos.insert(name.clone());
                }
                TopLevel::TopLevelComponente(c) => {
                    inventario.tipos.insert(c.nome.clone());
                    let so_o_titulo = matches!(
                        c.props.as_slice(),
                        [p] if p.name == "titulo" && matches!(p.r#type, Some(Type::TypeString { .. }))
                    );
                    if c.nome == "Moldura" && so_o_titulo && c.estados.is_empty() {
                        inventario.molduras.push((*modulo).to_string());
                    }
                }
                _ => {}
            }
        }
    }
    let nome_do_principal = modulos[principal].0;
    inventario.usuario = modulos[principal].1.iter().find_map(|top| {
        let TopLevel::TopLevelRotas(r) = top else { return None };
        r.itens.iter().find_map(|i| match i {
            ItemDeRota::Usuario { destino, .. } => {
                let modulo = match &destino.modulo {
                    Some(m) => programa.modulo(nome_do_principal, m),
                    None => nome_do_principal,
                };
                programa.declaracoes(modulo).find_map(|t| match t {
                    TopLevel::TopLevelFunc { name, rettypes, .. } if *name == destino.nome => {
                        let ty = match rettypes.first()? {
                            Type::TypeOption { basetype, .. } => basetype.as_ref(),
                            outro => outro,
                        };
                        programa.nome(modulo, ty)
                    }
                    _ => None,
                })
            }
            _ => None,
        })
    });
    inventario
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin::Tipo;

    fn arvore(fonte: &str) -> crate::ast::Program {
        crate::parser::parse(&crate::lexer::lex(fonte).expect("lex")).expect("parse")
    }

    #[test]
    fn o_que_o_programa_declara() {
        let contas = arvore(
            "modelo Usuario\n    nome: string  tamanho 1..80\n    resumo: string  privado\nend\n\
             function atual(): Usuario?\n    return nil\nend\n",
        );
        let gastos = arvore(
            "import contas as c\nmodelo Gasto\n    dono: c.Usuario\n    valor: decimal?  casas 2\nend\n\
             record Dados\n    valor: decimal\nend\nenum Tipo\n    A\nend\n",
        );
        let app = arvore("import contas as quem\nimport gastos\nrotas web\n    usuario -> quem.atual\nend\n");
        let i = le(&[("contas", &contas), ("gastos", &gastos), ("app", &app)], 2);
        assert_eq!(i.usuario, Some(("contas".to_string(), "Usuario".to_string())));
        assert_eq!(i.tipos.iter().map(String::as_str).collect::<Vec<_>>(), ["Dados", "Gasto", "Tipo", "Usuario"]);
        let gasto = i.modelo("gastos", "Gasto").expect("Gasto");
        assert_eq!(gasto.campos[0].nome, "dono_id");
        assert_eq!(gasto.campos[0].tipo, Tipo::Relacao { alvo: i.usuario.clone().expect("usuário") });
        assert!(gasto.campos[1].opcional);
        assert_eq!(i.modelo("contas", "Usuario").expect("Usuario").rotulo().expect("rótulo").nome, "nome");
        assert!(i.molduras.is_empty());
    }
}
