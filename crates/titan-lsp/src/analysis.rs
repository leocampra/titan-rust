//! Hover e ir para a definição (PRD.md, T49; entre módulos e nos templates
//! desde a T191 e a T192).
//!
//! Os nomes do programa vêm de `CheckedProgram::uses`, o índice que o checker
//! monta ao resolver cada um. Os que o checker não vê como nomes, porque são
//! strings (`rota("detalhe")`) ou tags (`<ui.Cartao>`), se leem do texto.

use std::path::{Path, PathBuf};

use titanc::ast::{Componente, Loc, TopLevel};
use titanc::checker::type_name;
use titanc::editor::{Analise, Lugar, normaliza};

use crate::projeto::e_html;
use crate::texto::{Aspas, e_de_nome, nome_entre_aspas};

/// O que há sob o cursor.
pub struct Achado {
    pub inicio: Loc,
    /// Em caracteres.
    pub tamanho: usize,
    /// Markdown.
    pub texto: String,
    pub onde: Option<(PathBuf, Loc)>,
}

fn codigo(texto: &str) -> String {
    format!("```titan\n{texto}\n```")
}

/// O índice do cursor no texto, em caracteres.
pub fn indice(texto: &[char], cursor: Loc) -> usize {
    let mut linha = 1;
    let mut i = 0;
    while linha < cursor.line && i < texto.len() {
        if texto[i] == '\n' {
            linha += 1;
        }
        i += 1;
    }
    let mut col = 1;
    while col < cursor.col && i < texto.len() && texto[i] != '\n' {
        i += 1;
        col += 1;
    }
    i
}

/// A posição de um índice do texto.
pub fn posicao(texto: &[char], indice: usize) -> Loc {
    let antes = &texto[..indice.min(texto.len())];
    let inicio = antes.iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1);
    Loc { line: antes.iter().filter(|c| **c == '\n').count() + 1, col: antes.len() - inicio + 1 }
}

pub fn sob_o_cursor(a: &Analise, caminho: &Path, texto: &str, cursor: Loc) -> Option<Achado> {
    let lugar = a.lugar(caminho)?;
    let chars: Vec<char> = texto.chars().collect();
    let em = indice(&chars, cursor);
    if let Some((de, inicio, nome)) = nome_entre_aspas(&chars, em, e_html(caminho)) {
        let achado = |texto, onde| Achado { inicio: posicao(&chars, inicio), tamanho: nome.chars().count(), texto, onde };
        return match de {
            Aspas::Rota => {
                let rotas: Vec<_> = a.rotas().into_iter().filter(|r| r.nome == nome).collect();
                let alvo = &rotas.first()?.controlador;
                let linhas: Vec<String> =
                    rotas.iter().map(|r| format!("{} {} -> {}", r.metodo.http(), r.caminho, r.nome)).collect();
                Some(achado(codigo(&linhas.join("\n")), a.onde_do_alvo(alvo)))
            }
            Aspas::Tarefa => {
                let tarefa = a.tarefas().iter().find(|t| t.nome == nome)?;
                let params: Vec<String> =
                    tarefa.parametros.iter().map(|(n, t)| format!("{n}: {}", type_name(t))).collect();
                Some(achado(codigo(&format!("tarefa {nome}({})", params.join(", "))), a.onde_do_alvo(&tarefa.alvo)))
            }
            Aspas::Traducao => {
                let textos = a.traducoes().textos(&nome);
                let (arquivo, posicoes) = a.traducoes().onde.as_ref()?;
                let onde = posicoes.get(&nome).map(|loc| (normaliza(arquivo), *loc));
                onde.as_ref()?;
                let linhas: Vec<String> = textos.iter().map(|(i, m)| format!("- **{i}**: {m}")).collect();
                Some(achado(linhas.join("\n"), onde))
            }
            Aspas::Arquivo => {
                let arquivo = normaliza(&caminho.parent()?.join(&nome));
                let onde = arquivo.is_file().then_some((arquivo, Loc { line: 1, col: 1 }));
                Some(achado(format!("`{nome}`"), onde))
            }
        };
    }
    if a.ilegiveis.contains(caminho) {
        return None;
    }
    if let Some(uso) = a.uso_em(caminho, cursor) {
        // A posição do uso, na linha do cursor: a `Loc` de um template vem
        // deslocada.
        let inicio = Loc { line: cursor.line, col: uso.use_loc.col };
        let texto = match uso.type_name.as_str() {
            "módulo" | "capability" => format!("{} {}", uso.type_name, uso.name),
            assinatura if assinatura.starts_with('(') => format!("function {}{assinatura}", uso.name),
            tipo => format!("{}: {tipo}", uso.name),
        };
        let onde = a.definicao(caminho, uso);
        return Some(Achado { inicio, tamanho: uso.name.chars().count(), texto: codigo(&texto), onde });
    }
    let palavra = palavra(&chars, em)?;
    if lugar.template.is_some() { da_tag(a, lugar, &chars, palavra) } else { do_import(a, lugar, &chars, palavra) }
}

/// O nome, com os pontos (`ui.Cartao`), em volta do índice.
fn palavra(texto: &[char], em: usize) -> Option<(usize, String)> {
    let e_do_nome = |c: &char| e_de_nome(*c) || *c == '.';
    let inicio = texto[..em].iter().rposition(|c| !e_do_nome(c)).map_or(0, |i| i + 1);
    let fim = texto[em..].iter().position(|c| !e_do_nome(c)).map_or(texto.len(), |i| em + i);
    (inicio < fim).then(|| (inicio, texto[inicio..fim].iter().collect()))
}

/// As props, como estão na declaração.
pub fn declaracao(c: &Componente, a: &Analise, modulo: usize) -> String {
    let mut linhas = vec![format!("componente {}", c.nome)];
    for (nome, tipo) in a.campos(modulo, &c.nome) {
        linhas.push(format!("    prop {nome}: {tipo}"));
    }
    linhas.push("end".to_string());
    linhas.join("\n")
}

/// `<ui.Cartao ...>` e `</ui.Cartao>`: o componente.
fn da_tag(a: &Analise, lugar: Lugar, texto: &[char], (inicio, nome): (usize, String)) -> Option<Achado> {
    let abre = inicio.checked_sub(1).map(|i| texto[i]);
    let fecha = abre == Some('/') && inicio.checked_sub(2).map(|i| texto[i]) == Some('<');
    if abre != Some('<') && !fecha {
        return None;
    }
    let (modulo, componente) = componente_da_tag(a, lugar.modulo, &nome)?;
    let onde = (normaliza(&a.grafo.modulos[modulo].caminho), componente.loc);
    Some(Achado {
        inicio: posicao(texto, inicio),
        tamanho: nome.chars().count(),
        texto: codigo(&declaracao(componente, a, modulo)),
        onde: Some(onde),
    })
}

/// O componente de uma tag (`Cartao` ou `ui.Cartao`), visto do `modulo`.
pub fn componente_da_tag<'a>(a: &'a Analise, modulo: usize, tag: &str) -> Option<(usize, &'a Componente)> {
    let (modulo, nome) = match tag.split_once('.') {
        Some((local, nome)) => (a.importados(modulo).into_iter().find(|(l, _)| l == local)?.1, nome),
        None => (modulo, tag),
    };
    a.componentes(modulo).find(|c| c.nome == nome).map(|c| (modulo, c))
}

/// `import catalogo`: o arquivo do módulo.
fn do_import(a: &Analise, lugar: Lugar, texto: &[char], (inicio, nome): (usize, String)) -> Option<Achado> {
    let onde = posicao(texto, inicio);
    let programa = &a.grafo.modulos[lugar.modulo].programa;
    let real = programa.iter().find_map(|top| match top {
        TopLevel::TopLevelImport { loc, localname, modname } if loc.line == onde.line => {
            (nome == *modname || nome == *localname).then_some(modname)
        }
        _ => None,
    })?;
    let modulo = a.grafo.modulo(real);
    Some(Achado {
        inicio: onde,
        tamanho: nome.chars().count(),
        texto: codigo(&format!("{} {real}", if modulo.is_some() { "módulo" } else { "capability" })),
        onde: modulo.map(|m| (normaliza(&m.caminho), Loc { line: 1, col: 1 })),
    })
}
