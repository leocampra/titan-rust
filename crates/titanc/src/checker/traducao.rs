//! `t("chave", {nome = x})` e o `formata` (Titan Web, T184).
//!
//! O checker de cada módulo confere os tipos e anota o uso; o driver, que
//! conhece a pasta `traducoes/`, confere a chave e os valores
//! ([`confere_usos_de_traducao`]) e deixa a mensagem de cada idioma na
//! árvore, para o codegen dos dois alvos.

use super::rotas::{distancia, lista_de_nomes};
use super::*;
use crate::ast::FieldName;
use crate::traducoes::{LINGUAS_DO_FORMATA, PorIdioma, Traducoes};

/// A mensagem de um `t(...)` em cada idioma, posta pelo driver.
pub type CelulaDaTraducao = std::sync::Arc<std::sync::OnceLock<PorIdioma>>;

/// Um `t(chave, ...)` de um módulo, para o driver conferir.
#[derive(Debug, Clone, PartialEq)]
pub struct UsoDeTraducao {
    pub loc: Loc,
    pub chave: String,
    pub valores: Vec<(Loc, String, Type)>,
    pub celula: CelulaDaTraducao,
}

/// Confere os `t(...)` de um módulo contra as traduções do programa.
pub fn confere_usos_de_traducao(usos: &[UsoDeTraducao], traducoes: &Traducoes) -> Vec<CheckError> {
    let mut erros = Vec::new();
    for uso in usos {
        let mut erro = |loc: Loc, message: String| erros.push(CheckError { message, loc });
        let chave = &uso.chave;
        if traducoes.mensagens.is_empty() {
            erro(
                uso.loc,
                format!(
                    "`t(\"{chave}\")` mostra uma mensagem traduzida, e o programa não tem nenhuma: crie \
                     'traducoes/pt-BR.toml', ao lado do titan.toml, com `{chave} = \"...\"`."
                ),
            );
            continue;
        }
        let Some(por_idioma) = traducoes.mensagens.get(chave) else {
            let parecidas: Vec<&str> = traducoes
                .mensagens
                .keys()
                .map(String::as_str)
                .filter(|c| distancia(c, chave) <= 2 || c.ends_with(&format!(".{chave}")))
                .take(5)
                .collect();
            let dica = if parecidas.is_empty() {
                String::new()
            } else {
                format!(" Quis dizer {}?", lista_de_nomes(&parecidas))
            };
            erro(uso.loc, format!("a chave '{chave}' não está em 'traducoes/pt-BR.toml'.{dica}"));
            continue;
        };
        let mensagem = &por_idioma[0].1;
        let pedidos = mensagem.valores();
        let mut ok = true;
        for (loc, nome, ty) in &uso.valores {
            if !pedidos.contains(nome.as_str()) {
                erro(*loc, format!("a mensagem '{chave}' não usa `{{{nome}}}`."));
                ok = false;
            } else if nome == "n" && mensagem.plural() && *ty != Type::Integer {
                erro(
                    *loc,
                    format!("o 'n' de '{chave}' escolhe a forma do plural, e precisa ser integer, não {}.", type_name(ty)),
                );
                ok = false;
            }
        }
        let faltam: Vec<&str> =
            pedidos.iter().copied().filter(|p| !uso.valores.iter().any(|(_, n, _)| n == p)).collect();
        if !faltam.is_empty() {
            let exemplo: Vec<String> = faltam.iter().map(|n| format!("{n} = ...")).collect();
            erro(
                uso.loc,
                format!(
                    "a mensagem '{chave}' pede {}: `t(\"{chave}\", {{{}}})`.",
                    lista_de_nomes(&faltam),
                    exemplo.join(", ")
                ),
            );
            ok = false;
        }
        if ok {
            let _ = uso.celula.set(por_idioma.clone());
        }
    }
    erros
}

/// O `formata` só conhece alguns idiomas: um programa traduzido para outro
/// não o usa. Devolve a mensagem do primeiro que não dá.
pub fn formata_nao_conhece(traducoes: &Traducoes) -> Option<String> {
    let idioma = traducoes
        .idiomas
        .iter()
        .find(|i| !LINGUAS_DO_FORMATA.contains(&i.split('-').next().unwrap_or_default()))?;
    Some(format!(
        "a capability 'formata' não sabe como se escreve em '{idioma}' (de 'traducoes/{idioma}.toml'): ela \
         conhece {}. Escreva os números e as datas com `decimal.formata` e `tempo.formata`.",
        LINGUAS_DO_FORMATA.join(", ")
    ))
}

impl Checker {
    /// O valor inicial de uma variável de módulo é de antes de qualquer
    /// requisição: o texto ficaria em pt-BR para todo mundo.
    pub(super) fn congela_o_idioma(&mut self, loc: Loc, o_que: &str) {
        self.error(
            loc,
            format!(
                "`{o_que}` depende do idioma da requisição, e o valor inicial de uma variável de módulo é \
                 calculado uma vez, antes de qualquer uma: ele ficaria em {}. Chame-o na função que mostra o texto.",
                crate::traducoes::BASE
            ),
        );
    }

    /// `t("chave", {nome = x})`: a chave é um literal, e os valores são os
    /// que o `..` aceita.
    pub(super) fn check_uso_de_traducao(&mut self, loc: Loc, args: &[Exp]) -> Option<TypedExp> {
        let Some(Exp::ExpString { value: chave, .. }) = args.first() else {
            self.error(
                loc,
                "o primeiro argumento de `t` é a chave da mensagem, entre aspas, como está em \
                 'traducoes/pt-BR.toml': `t(\"carrinho.itens\", {n = total})`.",
            );
            return None;
        };
        if self.em_inicializador {
            self.congela_o_idioma(loc, &format!("t(\"{chave}\")"));
            return None;
        }
        let campos: &[ast::Field] = match &args[1..] {
            [] => &[],
            [Exp::ExpInitList { fields, .. }] => fields,
            _ => {
                self.error(
                    loc,
                    format!("os valores de `t` vão numa tabela, com o nome de cada um: `t(\"{chave}\", {{nome = x}})`."),
                );
                return None;
            }
        };
        let mut valores = Vec::new();
        let mut typed = Vec::new();
        let mut ok = true;
        for campo in campos {
            let FieldName::Name(nome) = &campo.name else {
                self.error(campo.loc, format!("cada valor de `t` tem um nome: `t(\"{chave}\", {{nome = x}})`."));
                ok = false;
                continue;
            };
            if valores.iter().any(|(_, n, _)| n == nome) {
                self.error(campo.loc, format!("o valor '{nome}' está duas vezes em `t(\"{chave}\", ...)`."));
                ok = false;
                continue;
            }
            let Some(valor) = self.check_exp(&campo.exp, None) else {
                ok = false;
                continue;
            };
            if self.reject_option(&valor) {
                ok = false;
                continue;
            }
            if !matches!(
                valor.ty,
                Type::String | Type::Integer | Type::Float | Type::Decimal | Type::Data | Type::DataHora
            ) {
                self.error(
                    valor.loc,
                    format!(
                        "o valor '{nome}' de `t` precisa ser string, integer, float, decimal, data ou data_hora, não {}.",
                        type_name(&valor.ty)
                    ),
                );
                ok = false;
                continue;
            }
            valores.push((campo.loc, nome.clone(), valor.ty.clone()));
            typed.push((nome.clone(), valor));
        }
        if !ok {
            return None;
        }
        let celula = CelulaDaTraducao::default();
        self.traducoes_usadas.push(UsoDeTraducao { loc, chave: chave.clone(), valores, celula: celula.clone() });
        Some(TypedExp {
            loc,
            ty: Type::String,
            kind: TypedExpKind::Traducao { chave: chave.clone(), valores: typed, celula },
        })
    }
}
