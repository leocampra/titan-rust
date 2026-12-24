//! As traduções do programa (Titan Web, T184): `traducoes/*.toml`.
//!
//! ```toml
//! # traducoes/pt-BR.toml
//! bem_vindo = "Olá, {nome}!"
//!
//! [carrinho]
//! itens = { zero = "Carrinho vazio", um = "Um item", outros = "{n} itens" }
//! ```
//!
//! `t("carrinho.itens", {n = total})` mostra a mensagem no idioma da
//! requisição. O `pt-BR.toml` é a base: as chaves são as dele, e os outros
//! idiomas têm todas, com os mesmos valores. O que falta é erro de
//! compilação, com a lista: nenhuma página sai meio traduzida.
//!
//! As mensagens vão para dentro do código, já em pedaços: nada é lido nem
//! interpretado quando o programa roda, e o navegador recebe só as que os
//! componentes dele usam.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::ast::Loc;
use crate::checker::CheckError;
use crate::grafo::{Disco, Fontes};

/// A pasta das traduções, ao lado do `titan.toml`.
pub const PASTA: &str = "traducoes";

/// O idioma das chaves, e o de quem não pede nenhum que o programa tenha.
pub const BASE: &str = "pt-BR";

/// As línguas que o `formata` sabe escrever (o `titan_tempo::idioma`).
pub const LINGUAS_DO_FORMATA: &[&str] = &["pt", "en", "es", "fr", "de", "it"];

/// Um pedaço de uma mensagem.
#[derive(Debug, Clone, PartialEq)]
pub enum Parte {
    Texto(String),
    /// `{nome}`.
    Valor(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Mensagem {
    Simples(Vec<Parte>),
    /// Escolhida pelo valor `n`: `zero` (se houver) para 0, `um` para 1, e
    /// `outros` para o resto.
    Plural { zero: Option<Vec<Parte>>, um: Vec<Parte>, outros: Vec<Parte> },
}

impl Mensagem {
    fn formas(&self) -> Vec<&Vec<Parte>> {
        match self {
            Mensagem::Simples(p) => vec![p],
            Mensagem::Plural { zero, um, outros } => zero.iter().chain([um, outros]).collect(),
        }
    }

    pub fn plural(&self) -> bool {
        matches!(self, Mensagem::Plural { .. })
    }

    /// Os valores que a mensagem pede, com o `n` do plural.
    pub fn valores(&self) -> BTreeSet<&str> {
        let mut nomes: BTreeSet<&str> = self
            .formas()
            .into_iter()
            .flatten()
            .filter_map(|p| match p {
                Parte::Valor(n) => Some(n.as_str()),
                Parte::Texto(_) => None,
            })
            .collect();
        if self.plural() {
            nomes.insert("n");
        }
        nomes
    }
}

/// Uma mensagem em todos os idiomas, na ordem de [`Traducoes::idiomas`].
pub type PorIdioma = Vec<(String, Mensagem)>;

/// As traduções do programa. Sem a pasta, só o pt-BR, sem mensagens.
#[derive(Debug, Clone, PartialEq)]
pub struct Traducoes {
    /// O pt-BR primeiro, e os outros em ordem alfabética.
    pub idiomas: Vec<String>,
    pub mensagens: BTreeMap<String, PorIdioma>,
    /// O arquivo da base e a posição de cada chave nele, para o editor (T191).
    pub onde: Option<(PathBuf, BTreeMap<String, Loc>)>,
}

impl Default for Traducoes {
    fn default() -> Traducoes {
        Traducoes { idiomas: vec![BASE.to_string()], mensagens: BTreeMap::new(), onde: None }
    }
}

/// Um erro num arquivo de `traducoes/`.
#[derive(Debug, Clone, PartialEq)]
pub struct Erro {
    pub caminho: PathBuf,
    pub loc: Loc,
    pub mensagem: String,
}

impl Erro {
    /// Com o caminho na mensagem, como o compilador o mostra.
    pub fn no_compilador(self) -> CheckError {
        CheckError { loc: self.loc, message: format!("em '{}': {}", self.caminho.display(), self.mensagem) }
    }
}

/// Um arquivo lido: cada chave, com a posição e a mensagem.
type Arquivo = BTreeMap<String, (Loc, Mensagem)>;

/// Lê `raiz/traducoes/`. Os erros vêm com o arquivo e a posição.
pub fn carrega(raiz: &Path) -> Result<Traducoes, Vec<CheckError>> {
    carrega_de(raiz, &Disco).map_err(|erros| erros.into_iter().map(Erro::no_compilador).collect())
}

/// [`carrega`], com os textos que estão abertos no editor (T191).
pub fn carrega_de(raiz: &Path, fontes: &dyn Fontes) -> Result<Traducoes, Vec<Erro>> {
    let pasta = raiz.join(PASTA);
    let Ok(entradas) = std::fs::read_dir(&pasta) else {
        return Ok(Traducoes::default());
    };
    let mut caminhos: Vec<PathBuf> = entradas
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .collect();
    caminhos.sort();
    if caminhos.is_empty() {
        return Ok(Traducoes::default());
    }
    let mut erros = Vec::new();
    let mut lidos: Vec<(String, PathBuf, Arquivo)> = Vec::new();
    for caminho in caminhos {
        let idioma = caminho.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
        let no_inicio = |m: String| erro(&caminho, Loc { line: 1, col: 1 }, m);
        if !codigo_valido(&idioma) {
            erros.push(no_inicio(format!(
                "o nome do arquivo é o idioma, como em 'pt-BR.toml', 'en.toml' ou 'es-MX.toml', e '{idioma}' não é um."
            )));
            continue;
        }
        match fontes.le(&caminho) {
            Ok(fonte) => {
                let arquivo = le(&fonte, &caminho, &mut erros);
                lidos.push((idioma, caminho, arquivo));
            }
            Err(e) => erros.push(no_inicio(format!("não deu para ler: {e}."))),
        }
    }
    let Some(i) = lidos.iter().position(|(idioma, ..)| idioma == BASE) else {
        if erros.is_empty() {
            erros.push(erro(
                &pasta.join(format!("{BASE}.toml")),
                Loc { line: 1, col: 1 },
                format!(
                    "falta este arquivo: as chaves são as do {BASE}, e os outros idiomas ({}) o traduzem.",
                    lidos.iter().map(|(i, ..)| i.as_str()).collect::<Vec<_>>().join(", ")
                ),
            ));
        }
        return Err(erros);
    };
    let base = lidos.remove(i);
    // Pelo código, e não pelo arquivo: 'en-GB.toml' vem antes de 'en.toml'.
    lidos.sort_by(|a, b| a.0.cmp(&b.0));
    lidos.insert(0, base);
    confere(&lidos, &mut erros);
    if !erros.is_empty() {
        return Err(erros);
    }
    let chaves: Vec<String> = lidos[0].2.keys().cloned().collect();
    let onde = (lidos[0].1.clone(), lidos[0].2.iter().map(|(chave, (loc, _))| (chave.clone(), *loc)).collect());
    let mensagens = chaves
        .into_iter()
        .map(|chave| {
            let por_idioma =
                lidos.iter().map(|(idioma, _, a)| (idioma.clone(), a[&chave].1.clone())).collect::<PorIdioma>();
            (chave, por_idioma)
        })
        .collect();
    Ok(Traducoes { idiomas: lidos.into_iter().map(|(i, ..)| i).collect(), mensagens, onde: Some(onde) })
}

fn erro(caminho: &Path, loc: Loc, mensagem: String) -> Erro {
    Erro { caminho: caminho.to_path_buf(), loc, mensagem }
}

/// `pt-BR`, `en`, `es-419`: a língua, e a região se houver.
fn codigo_valido(codigo: &str) -> bool {
    let (lingua, regiao) = match codigo.split_once('-') {
        Some((l, r)) => (l, Some(r)),
        None => (codigo, None),
    };
    (2..=3).contains(&lingua.len())
        && lingua.bytes().all(|b| b.is_ascii_lowercase())
        && regiao.is_none_or(|r| {
            (r.len() == 2 && r.bytes().all(|b| b.is_ascii_uppercase()))
                || (r.len() == 3 && r.bytes().all(|b| b.is_ascii_digit()))
        })
}

fn le(fonte: &str, caminho: &Path, erros: &mut Vec<Erro>) -> Arquivo {
    let mut arquivo = Arquivo::new();
    match toml::de::DeTable::parse(fonte) {
        Ok(tabela) => le_tabela(tabela.get_ref(), "", fonte, caminho, &mut arquivo, erros),
        Err(e) => {
            let loc = e.span().map_or(Loc { line: 1, col: 1 }, |s| posicao(fonte, s.start));
            erros.push(erro(caminho, loc, format!("TOML malformado: {}", e.message())));
        }
    }
    arquivo
}

fn posicao(fonte: &str, em: usize) -> Loc {
    let ate = &fonte[..em.min(fonte.len())];
    let inicio = ate.rfind('\n').map_or(0, |i| i + 1);
    Loc { line: ate.matches('\n').count() + 1, col: ate[inicio..].chars().count() + 1 }
}

fn le_tabela(
    tabela: &toml::de::DeTable<'_>,
    prefixo: &str,
    fonte: &str,
    caminho: &Path,
    arquivo: &mut Arquivo,
    erros: &mut Vec<Erro>,
) {
    use toml::de::DeValue as V;
    for (chave, valor) in tabela.iter() {
        let loc = posicao(fonte, chave.span().start);
        let nome = chave.get_ref().as_ref();
        if nome.is_empty() || !nome.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-') {
            erros.push(erro(
                caminho,
                loc,
                format!("a chave '{nome}' precisa ser um nome (letras, números, '_' e '-'); para agrupar, use uma seção, como [carrinho]."),
            ));
            continue;
        }
        let inteira = if prefixo.is_empty() { nome.to_string() } else { format!("{prefixo}.{nome}") };
        match valor.get_ref() {
            V::String(texto) => match partes(texto) {
                Ok(p) => {
                    arquivo.insert(inteira, (loc, Mensagem::Simples(p)));
                }
                Err(m) => erros.push(erro(caminho, loc, format!("na mensagem '{inteira}': {m}"))),
            },
            // O `outros` com um texto diz que é um plural, e não um grupo.
            V::Table(t) if t.iter().any(|(k, v)| k.get_ref() == "outros" && v.get_ref().is_str()) => {
                match plural(t) {
                    Ok(m) => {
                        arquivo.insert(inteira, (loc, m));
                    }
                    Err(m) => erros.push(erro(caminho, loc, format!("na mensagem '{inteira}': {m}"))),
                }
            }
            V::Table(t) => le_tabela(t, &inteira, fonte, caminho, arquivo, erros),
            _ => erros.push(erro(
                caminho,
                loc,
                format!("a mensagem '{inteira}' precisa ser um texto, ou um plural: {{ um = \"...\", outros = \"...\" }}."),
            )),
        }
    }
}

fn plural(tabela: &toml::de::DeTable<'_>) -> Result<Mensagem, String> {
    let mut formas: BTreeMap<&str, Vec<Parte>> = BTreeMap::new();
    for (chave, valor) in tabela.iter() {
        let nome = chave.get_ref().as_ref();
        if !matches!(nome, "zero" | "um" | "outros") {
            return Err(format!("as formas de um plural são 'zero' (se quiser), 'um' e 'outros', e não '{nome}'."));
        }
        let Some(texto) = valor.get_ref().as_str() else {
            return Err(format!("a forma '{nome}' do plural precisa ser um texto."));
        };
        formas.insert(nome, partes(texto)?);
    }
    let Some(um) = formas.remove("um") else {
        return Err("falta a forma 'um' do plural.".to_string());
    };
    let outros = formas.remove("outros").expect("quem chama viu o 'outros'");
    Ok(Mensagem::Plural { zero: formas.remove("zero"), um, outros })
}

/// `"Olá, {nome}!"` em pedaços. `{{` e `}}` são as chaves de verdade.
fn partes(texto: &str) -> Result<Vec<Parte>, String> {
    let mut saida = Vec::new();
    let mut atual = String::new();
    let mut resto = texto.chars().peekable();
    while let Some(c) = resto.next() {
        match c {
            '{' if resto.peek() == Some(&'{') => {
                resto.next();
                atual.push('{');
            }
            '}' if resto.peek() == Some(&'}') => {
                resto.next();
                atual.push('}');
            }
            '{' => {
                let mut nome = String::new();
                loop {
                    match resto.next() {
                        Some('}') => break,
                        Some(c) => nome.push(c),
                        None => return Err("um `{` sem o `}`; para escrever a chave, use `{{`.".to_string()),
                    }
                }
                let valido = nome.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                    && nome.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                if !valido {
                    return Err(format!(
                        "`{{{nome}}}` não é o nome de um valor; para escrever as chaves, use `{{{{` e `}}}}`."
                    ));
                }
                if !atual.is_empty() {
                    saida.push(Parte::Texto(std::mem::take(&mut atual)));
                }
                saida.push(Parte::Valor(nome));
            }
            '}' => return Err("um `}` sem o `{`; para escrever a chave, use `}}`.".to_string()),
            c => atual.push(c),
        }
    }
    if !atual.is_empty() {
        saida.push(Parte::Texto(atual));
    }
    Ok(saida)
}

/// Os outros idiomas contra a base: as mesmas chaves, com os mesmos valores.
fn confere(lidos: &[(String, PathBuf, Arquivo)], erros: &mut Vec<Erro>) {
    let (_, _, base) = &lidos[0];
    for (idioma, caminho, arquivo) in &lidos[1..] {
        let faltam: Vec<&str> = base.keys().filter(|c| !arquivo.contains_key(*c)).map(String::as_str).collect();
        if !faltam.is_empty() {
            erros.push(erro(
                caminho,
                Loc { line: 1, col: 1 },
                format!("faltam {} no '{idioma}', que estão no {BASE}: {}.", quantas(faltam.len()), lista(&faltam)),
            ));
        }
        for (chave, (loc, mensagem)) in arquivo {
            let Some((_, da_base)) = base.get(chave) else {
                erros.push(erro(caminho, *loc, format!("a chave '{chave}' não existe no {BASE}.toml.")));
                continue;
            };
            if mensagem.plural() != da_base.plural() {
                let (aqui, la) = if mensagem.plural() { ("um plural", "um texto só") } else { ("um texto só", "um plural") };
                erros.push(erro(caminho, *loc, format!("a mensagem '{chave}' é {aqui}, e no {BASE} ela é {la}.")));
                continue;
            }
            let (aqui, la) = (mensagem.valores(), da_base.valores());
            for sobra in aqui.difference(&la) {
                erros.push(erro(
                    caminho,
                    *loc,
                    format!("a mensagem '{chave}' usa `{{{sobra}}}`, que não está na do {BASE}."),
                ));
            }
            for falta in la.difference(&aqui) {
                erros.push(erro(
                    caminho,
                    *loc,
                    format!("a mensagem '{chave}' não usa `{{{falta}}}`, que está na do {BASE}."),
                ));
            }
        }
    }
}

fn quantas(n: usize) -> String {
    if n == 1 { "1 chave".to_string() } else { format!("{n} chaves") }
}

/// Até dez nomes; o resto, contado.
fn lista(nomes: &[&str]) -> String {
    let mostrados: Vec<String> = nomes.iter().take(10).map(|n| format!("'{n}'")).collect();
    let resto = nomes.len().saturating_sub(10);
    let mut s = mostrados.join(", ");
    if resto > 0 {
        s.push_str(&format!(" e mais {resto}"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pasta(rotulo: &str, arquivos: &[(&str, &str)]) -> PathBuf {
        let raiz = std::env::temp_dir().join(format!("titanc-traducoes-{rotulo}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        std::fs::create_dir_all(raiz.join(PASTA)).expect("cria");
        for (nome, conteudo) in arquivos {
            std::fs::write(raiz.join(PASTA).join(nome), conteudo).expect("grava");
        }
        raiz
    }

    fn erros(rotulo: &str, arquivos: &[(&str, &str)]) -> Vec<String> {
        let raiz = pasta(rotulo, arquivos);
        let e = carrega(&raiz).expect_err("deveria falhar");
        let _ = std::fs::remove_dir_all(&raiz);
        let prefixo = format!("em '{}/", raiz.join(PASTA).display());
        e.into_iter()
            .map(|e| format!("{}:{} {}", e.loc.line, e.loc.col, e.message.replace(&prefixo, "'")))
            .collect()
    }

    #[test]
    fn le_os_idiomas_os_grupos_e_o_plural() {
        let raiz = pasta(
            "ok",
            &[
                ("en.toml", "ola = \"Hello, {nome}!\"\n[carrinho]\nitens = { um = \"One item\", outros = \"{n} items\" }\n"),
                (
                    "pt-BR.toml",
                    "ola = \"Olá, {nome}! {{x}}\"\n[carrinho]\nitens = { zero = \"Vazio\", um = \"Um item\", outros = \"{n} itens\" }\n",
                ),
                ("leia-me.txt", "não é um idioma"),
            ],
        );
        let t = carrega(&raiz).expect("carrega");
        let _ = std::fs::remove_dir_all(&raiz);
        assert_eq!(t.idiomas, ["pt-BR", "en"]);
        assert_eq!(t.mensagens.keys().collect::<Vec<_>>(), ["carrinho.itens", "ola"]);
        let texto = |s: &str| Parte::Texto(s.to_string());
        assert_eq!(
            t.mensagens["ola"][0].1,
            Mensagem::Simples(vec![texto("Olá, "), Parte::Valor("nome".into()), texto("! {x}")])
        );
        assert_eq!(
            t.mensagens["carrinho.itens"][1].1,
            Mensagem::Plural { zero: None, um: vec![texto("One item")], outros: vec![Parte::Valor("n".into()), texto(" items")] }
        );
        assert_eq!(carrega(Path::new("/nao/existe")).expect("sem a pasta"), Traducoes::default());
    }

    #[test]
    fn cada_erro_diz_o_arquivo_e_a_posicao() {
        for (rotulo, arquivos, esperado) in [
            ("sem-base", &[("en.toml", "a = \"b\"")][..], "1:1 'pt-BR.toml': falta este arquivo"),
            ("nome", &[("portugues.toml", "a = \"b\"")], "'portugues.toml': o nome do arquivo é o idioma"),
            ("toml", &[("pt-BR.toml", "a = \"b\"\nc = \n")], "2:5 'pt-BR.toml': TOML malformado"),
            ("tipo", &[("pt-BR.toml", "\na = 3")], "2:1 'pt-BR.toml': a mensagem 'a' precisa ser um texto"),
            ("chave", &[("pt-BR.toml", "\"a b\" = \"x\"")], "1:1 'pt-BR.toml': a chave 'a b' precisa ser um nome"),
            ("aberta", &[("pt-BR.toml", "[g]\na = \"x {n\"")], "2:1 'pt-BR.toml': na mensagem 'g.a': um `{` sem o `}`"),
            ("fechada", &[("pt-BR.toml", "a = \"x }\"")], "na mensagem 'a': um `}` sem o `{`"),
            ("valor", &[("pt-BR.toml", "a = \"{o nome}\"")], "`{o nome}` não é o nome de um valor"),
            ("forma", &[("pt-BR.toml", "a = { poucos = \"x\", um = \"y\", outros = \"z\" }")], "e não 'poucos'."),
            ("sem-um", &[("pt-BR.toml", "a = { outros = \"z\" }")], "falta a forma 'um' do plural."),
            (
                "faltam",
                &[("pt-BR.toml", "a = \"1\"\nb = \"2\"\nc = \"3\""), ("en.toml", "b = \"2\"")],
                "1:1 'en.toml': faltam 2 chaves no 'en', que estão no pt-BR: 'a', 'c'.",
            ),
            ("sobra", &[("pt-BR.toml", "a = \"1\""), ("en.toml", "a = \"1\"\nz = \"2\"")], "2:1 'en.toml': a chave 'z' não existe"),
            (
                "valores",
                &[("pt-BR.toml", "a = \"{nome}\""), ("en.toml", "a = \"{name}\"")],
                "a mensagem 'a' usa `{name}`, que não está na do pt-BR.",
            ),
            ("faltou-valor", &[("pt-BR.toml", "a = \"{nome}\""), ("en.toml", "a = \"x\"")], "não usa `{nome}`"),
            (
                "plural",
                &[("pt-BR.toml", "a = { um = \"1\", outros = \"2\" }"), ("en.toml", "a = \"x\"")],
                "a mensagem 'a' é um texto só, e no pt-BR ela é um plural.",
            ),
        ] {
            let e = erros(rotulo, arquivos);
            assert!(e.iter().any(|e| e.contains(esperado)), "{rotulo}: {e:#?}");
        }
    }
}
