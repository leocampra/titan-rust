//! Os templates dos componentes (Titan Web, T136).
//!
//! `visao "lista.html"` aponta para um arquivo HTML ao lado do `.titan`, com
//! a sintaxe:
//!
//! ```text
//! {exp}                       texto escapado (string, número, decimal ou data)
//! {#se c} ... {:senao se d} ... {:senao} ... {/se}
//! {#para x em xs} ... {:vazio} ... {/para}       (`para k, v em m` num map)
//! {@filhos}                   o HTML que quem usa o componente pôs dentro dele
//! <Outro prop={exp} texto="a {b}">filhos</Outro>   (ou `<modulo.Outro>`)
//! <button onclick={f}>        evento: `f` é função do componente, sem parâmetros
//! <input oninput={f}>         `f(valor: string)` recebe o valor do campo (T165)
//! <input type="checkbox" onchange={f}>   `f(marcada: boolean)`, a caixa (T165)
//! <form acao={rota("produtos.cria")}> ... </form>   formulário tipado (T163)
//! {@erro campo}               a mensagem do campo no envio que falhou (T163)
//! ```
//!
//! O template **não** ganha nó próprio no checker nem nos codegens: ele vira
//! Titan comum, como o resto do componente (T135). Para `componente Lista`:
//!
//! ```text
//! function ListaInstancia:titan_visao(titan_filhos: string): string
//!     local titan_partes: {string} = {}
//!     titan_partes[#titan_partes + 1] = "<ul>"
//!     ...                                   -- um `if`, um `for`, um push por trecho
//!     return titan_junta(titan_partes)
//! end
//! function titan_render_lista(props: Lista, titan_filhos: string): string
//!     local titan_instancia = ListaInstancia.novo(props)
//!     return titan_instancia:titan_visao(titan_filhos)
//! end
//! ```
//!
//! O render do servidor e o do navegador são, por isso, o mesmo código nos
//! dois alvos — a paridade que a T124 já confere.
//!
//! **Posições.** Os erros de sintaxe do template saem com o caminho do
//! `.html` e a posição dentro dele. As expressões vão para o checker com a
//! linha deslocada em `BASE_DE_LINHA × (k + 1)`, onde `k` é o índice do
//! template no módulo; o driver desfaz o deslocamento e põe o caminho do
//! `.html` na mensagem ([`posicao_no_template`]).

use std::path::{Path, PathBuf};

use crate::ast::{
    Args, Componente, Decl, Exp, Field, FieldName, Loc, Program, Stat, Then, TopLevel, Type, Var,
};
use crate::lexer;
use crate::parser::{self, ParseError};

/// O deslocamento das linhas das expressões de template (ver o módulo).
pub const BASE_DE_LINHA: usize = 1_000_000;

/// Para a `Loc` de uma expressão de template: o índice do template no
/// módulo e a posição dentro do `.html`. `None` para uma `Loc` do `.titan`.
pub fn posicao_no_template(loc: Loc) -> Option<(usize, Loc)> {
    (loc.line >= BASE_DE_LINHA).then(|| {
        (loc.line / BASE_DE_LINHA - 1, Loc { line: loc.line % BASE_DE_LINHA, col: loc.col })
    })
}

/// Um erro de template: o arquivo e o erro, com a posição dentro dele.
#[derive(Debug)]
pub struct ErroDeTemplate {
    pub caminho: PathBuf,
    pub erro: ParseError,
}

/// O que a leitura dos templates de um módulo devolve.
#[derive(Debug, Default)]
pub struct Templates {
    /// Os caminhos dos templates lidos, na ordem dos índices das `Loc`.
    pub caminhos: Vec<PathBuf>,
    /// Cada `<Componente>` usado dentro de um template (T140).
    pub usos: Vec<UsoDeComponente>,
    /// O CSS de cada componente com `estilo`, já com o escopo e minificado
    /// (T141), na ordem dos componentes.
    pub estilos: Vec<String>,
}

/// Um `<Componente>` dentro de um template, para as conferências que
/// precisam de todos os módulos lidos (T140): um componente com eventos só
/// funciona dentro de outro como ilha, e as ilhas são raízes do cliente.
#[derive(Debug, Clone, PartialEq)]
pub struct UsoDeComponente {
    /// O template em que aparece, e a posição da tag nele.
    pub template: PathBuf,
    pub loc: Loc,
    /// O nome real do módulo do componente (o do grafo).
    pub modulo: String,
    pub nome: String,
    /// `carregar="..."`: é uma ilha.
    pub ilha: bool,
}

/// O atributo que marca uma raiz de componente no navegador (o `RAIZ` do
/// `componente.js`).
const RAIZ: &str = "data-titan-raiz";

/// Os gatilhos de `carregar`, e o que cada um espera.
pub const GATILHOS: [&str; 4] = ["imediato", "visivel", "ocioso", "interacao"];

/// Se o template se lê, sem olhar o programa (T192): quem completa num
/// `.html` pela metade escolhe assim o remendo, sem analisar cada um.
pub fn se_le(template: &str) -> bool {
    Leitor::novo(template, 0).documento().is_ok()
}

/// Lê o template de cada componente do módulo e acrescenta ao programa o
/// método `titan_visao` e a função `titan_render_<Nome>`. `modulo` é o nome
/// real do módulo no grafo (o de `<Componente>` sem prefixo numa ilha).
///
/// `le` é quem lê os arquivos: os templates do admin (T182) não estão no
/// disco, e os do editor (T191) podem ainda não ter sido salvos.
pub fn expande_com(
    programa: &mut Program,
    caminho_do_modulo: &Path,
    modulo: &str,
    le: &dyn Fn(&Path) -> std::io::Result<String>,
) -> Result<Templates, ErroDeTemplate> {
    let componentes: Vec<Componente> = programa
        .iter()
        .filter_map(|t| match t {
            TopLevel::TopLevelComponente(c) if c.visao.is_some() => Some(c.clone()),
            _ => None,
        })
        .collect();
    let base = caminho_do_modulo.parent().unwrap_or(Path::new("."));
    // O apelido de cada módulo importado (`import x as y`): uma ilha diz ao
    // navegador o nome real do módulo, que é o nome do arquivo `.js`.
    let apelidos: std::collections::HashMap<String, String> = programa
        .iter()
        .filter_map(|t| match t {
            TopLevel::TopLevelImport { localname, modname, .. } => Some((localname.clone(), modname.clone())),
            _ => None,
        })
        .collect();
    // O CSS de um componente vale para os elementos do template dele.
    for top in programa.iter() {
        if let TopLevel::TopLevelComponente(c) = top
            && let (Some(estilo), None) = (&c.estilo, &c.visao)
        {
            return Err(ErroDeTemplate {
                caminho: caminho_do_modulo.to_path_buf(),
                erro: ParseError {
                    message: format!(
                        "o `estilo` vale para os elementos do template do componente '{}', e ele não tem `visao`.",
                        c.nome
                    ),
                    loc: estilo.loc,
                },
            });
        }
    }
    let mut templates = Templates::default();
    let mut usa_ilha = false;
    let mut interativos = Vec::new();
    for c in componentes {
        let visao = c.visao.as_ref().expect("filtrado acima");
        // T141: o CSS com escopo, e a classe que os elementos do template
        // ganham.
        let escopo = c.estilo.as_ref().map(|_| crate::estilo::classe_do_componente(modulo, &c.nome));
        if let (Some(estilo), Some(classe)) = (&c.estilo, &escopo) {
            let caminho_css = base.join(&estilo.caminho);
            let css = le(&caminho_css).map_err(|e| ErroDeTemplate {
                caminho: caminho_do_modulo.to_path_buf(),
                erro: ParseError {
                    message: format!(
                        "não foi possível ler o estilo '{}' do componente '{}': {e}",
                        caminho_css.display(),
                        c.nome
                    ),
                    loc: estilo.loc,
                },
            })?;
            let escopado = crate::estilo::escopa(&css, classe)
                .map_err(|(loc, message)| ErroDeTemplate { caminho: caminho_css.clone(), erro: ParseError { message, loc } })?;
            templates.estilos.push(escopado);
        }
        let caminho = base.join(&visao.caminho);
        let fonte = le(&caminho).map_err(|e| ErroDeTemplate {
            caminho: caminho_do_modulo.to_path_buf(),
            erro: ParseError {
                message: format!(
                    "não foi possível ler o template '{}' do componente '{}': {e}",
                    caminho.display(),
                    c.nome
                ),
                loc: visao.loc,
            },
        })?;
        let indice = templates.caminhos.len();
        let erro = |erro: ParseError| ErroDeTemplate { caminho: caminho.clone(), erro };
        let nos = Leitor::novo(&fonte, indice).documento().map_err(erro)?;
        let mut gerador = Gerador {
            componente: &c,
            contador: 0,
            modulo,
            apelidos: &apelidos,
            template: &caminho,
            usos: Vec::new(),
            usa_ilha: false,
            interativo: false,
            escopo: escopo.as_deref(),
            na_cabeca: false,
            form: None,
            select: None,
            tipo_da_tag: None,
        };
        let gerados = gerador.gera(&nos).map_err(|mut e| {
            if let Some((_, real)) = posicao_no_template(e.loc) {
                e.loc = real;
            }
            erro(e)
        })?;
        usa_ilha |= gerador.usa_ilha;
        if gerador.interativo {
            interativos.push(c.nome.clone());
        }
        templates.usos.extend(gerador.usos);
        programa.extend(gerados);
        templates.caminhos.push(caminho);
    }
    for top in programa.iter_mut() {
        if let TopLevel::TopLevelComponente(c) = top
            && interativos.contains(&c.nome)
        {
            c.interativo = true;
        }
    }
    // Uma ilha leva as props em JSON (`json.codifica`), pela capability com
    // um nome que o programa não pode usar.
    if usa_ilha {
        programa.insert(
            0,
            TopLevel::TopLevelImport {
                loc: Loc { line: 1, col: 1 },
                localname: JSON_DA_ILHA.to_string(),
                modname: "json".to_string(),
            },
        );
    }
    Ok(templates)
}

/// O apelido com que o template importa o `json` para as props das ilhas.
const JSON_DA_ILHA: &str = "titan_json";

// ---- A árvore do template ---------------------------------------------------

#[derive(Debug, Clone)]
enum No {
    /// HTML do próprio template, que sai como está.
    Texto(String),
    Exp(Exp),
    Filhos,
    /// `loc` é a posição da tag, já deslocada como a das expressões.
    Elemento { loc: Loc, tag: String, atributos: Vec<Atributo>, filhos: Vec<No>, vazio: bool },
    /// `{@erro campo}` (T163), com a posição deslocada.
    Erro { loc: Loc, campo: String },
    Componente { loc: Loc, modulo: Option<String>, nome: String, atributos: Vec<Atributo>, filhos: Vec<No> },
    Se { ramos: Vec<(Exp, Vec<No>)>, senao: Option<Vec<No>> },
    Para { nomes: Vec<Decl>, exp: Exp, corpo: Vec<No>, vazio: Option<Vec<No>> },
}

#[derive(Debug, Clone)]
struct Atributo {
    loc: Loc,
    nome: String,
    valor: Valor,
}

#[derive(Debug, Clone)]
enum Valor {
    /// `disabled`, sem valor.
    Nenhum,
    /// Entre aspas, com `{exp}` no meio ou não.
    Partes(Vec<Parte>),
    /// `={exp}`.
    Exp(Exp),
}

#[derive(Debug, Clone)]
enum Parte {
    Texto(String),
    Exp(Exp),
    /// `class="{#se c}a{:senao}b{/se}"`: o único bloco que cabe num valor de
    /// atributo (a linguagem não tem operador ternário).
    Se { ramos: Vec<(Exp, Vec<Parte>)>, senao: Option<Vec<Parte>> },
}

/// O que encerrou uma sequência de partes de um valor de atributo.
enum FimDeParte {
    Aspa,
    Senao(Option<Exp>),
    FechaSe,
}

/// O que encerrou uma sequência de nós.
enum Fim {
    Eof,
    FechaTag(String, Loc),
    Senao(Option<Exp>, Loc),
    Vazio(Loc),
    FechaBloco(String, Loc),
}

/// Elementos sem fechamento (HTML Living Standard, "void elements").
const VAZIOS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr",
];

/// Atributos booleanos: com `={exp}`, aparecem ou não conforme o valor.
const BOOLEANOS: &[&str] = &[
    "allowfullscreen", "async", "autofocus", "autoplay", "checked", "controls", "default", "defer",
    "disabled", "formnovalidate", "hidden", "inert", "ismap", "itemscope", "loop", "multiple", "muted",
    "nomodule", "novalidate", "open", "playsinline", "readonly", "required", "reversed", "selected",
];

/// Os atributos ARIA de verdadeiro ou falso (T198). Neles a ausência não é o
/// mesmo que `false`: com `={exp}`, saem sempre, como `"true"` ou `"false"`.
const ARIA_BOOLEANOS: &[&str] = &[
    "aria-atomic", "aria-busy", "aria-checked", "aria-disabled", "aria-expanded", "aria-hidden",
    "aria-modal", "aria-multiline", "aria-multiselectable", "aria-pressed", "aria-readonly",
    "aria-required", "aria-selected",
];

/// Atributos que levam URL: valor vindo de dado passa por `titan_url`.
const DE_URL: &[&str] = &["href", "src", "action", "formaction", "poster", "cite", "data", "background"];

// ---- O leitor ----------------------------------------------------------------

struct Leitor {
    chars: Vec<char>,
    i: usize,
    line: usize,
    col: usize,
    indice: usize,
}

fn erro(loc: Loc, message: impl Into<String>) -> ParseError {
    ParseError { message: message.into(), loc }
}

fn e_nome(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' || c == ':'
}

impl Leitor {
    fn novo(fonte: &str, indice: usize) -> Leitor {
        Leitor { chars: fonte.chars().collect(), i: 0, line: 1, col: 1, indice }
    }

    fn loc(&self) -> Loc {
        Loc { line: self.line, col: self.col }
    }

    fn atual(&self) -> Option<char> {
        self.chars.get(self.i).copied()
    }

    fn adiante(&self, n: usize) -> Option<char> {
        self.chars.get(self.i + n).copied()
    }

    fn comeca_com(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(k, c)| self.adiante(k) == Some(c))
    }

    fn avanca(&mut self) -> Option<char> {
        let c = self.atual()?;
        self.i += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    fn pula_espacos(&mut self) {
        while self.atual().is_some_and(char::is_whitespace) {
            self.avanca();
        }
    }

    fn nome(&mut self) -> String {
        let mut s = String::new();
        while let Some(c) = self.atual().filter(|c| e_nome(*c)) {
            s.push(c);
            self.avanca();
        }
        s
    }

    fn documento(&mut self) -> Result<Vec<No>, ParseError> {
        let (nos, fim) = self.nos()?;
        match fim {
            Fim::Eof => Ok(nos),
            Fim::FechaTag(tag, loc) => Err(erro(loc, format!("`</{tag}>` fecha um elemento que não foi aberto."))),
            Fim::Senao(_, loc) => Err(erro(loc, "`{:senao}` fora de um `{#se}`.")),
            Fim::Vazio(loc) => Err(erro(loc, "`{:vazio}` fora de um `{#para}`.")),
            Fim::FechaBloco(b, loc) => Err(erro(loc, format!("`{{/{b}}}` sem o `{{#{b}}}` que ele fecha."))),
        }
    }

    /// Nós até o fim do arquivo, um fechamento de tag ou uma continuação de
    /// bloco.
    fn nos(&mut self) -> Result<(Vec<No>, Fim), ParseError> {
        let mut nos = Vec::new();
        let mut texto = String::new();
        let solta = |nos: &mut Vec<No>, texto: &mut String| {
            if !texto.is_empty() {
                nos.push(No::Texto(std::mem::take(texto)));
            }
        };
        loop {
            let loc = self.loc();
            match self.atual() {
                None => {
                    solta(&mut nos, &mut texto);
                    return Ok((nos, Fim::Eof));
                }
                Some('{') => {
                    solta(&mut nos, &mut texto);
                    match self.chave()? {
                        Chave::No(no) => nos.push(no),
                        Chave::Fim(fim) => return Ok((nos, fim)),
                    }
                }
                Some('<') if self.comeca_com("<!--") => {
                    // Comentário: não sai no HTML.
                    while !self.comeca_com("-->") {
                        if self.avanca().is_none() {
                            return Err(erro(loc, "comentário `<!--` sem o `-->` que o fecha."));
                        }
                    }
                    for _ in 0..3 {
                        self.avanca();
                    }
                }
                Some('<') if self.adiante(1) == Some('!') => {
                    // `<!doctype html>`: sai como está.
                    while let Some(c) = self.avanca() {
                        texto.push(c);
                        if c == '>' {
                            break;
                        }
                    }
                }
                Some('<') if self.adiante(1) == Some('/') => {
                    solta(&mut nos, &mut texto);
                    self.avanca();
                    self.avanca();
                    let tag = self.nome();
                    self.pula_espacos();
                    if self.avanca() != Some('>') || tag.is_empty() {
                        return Err(erro(loc, "fechamento de tag malformado: esperava `</nome>`."));
                    }
                    return Ok((nos, Fim::FechaTag(tag, loc)));
                }
                Some('<') if self.adiante(1).is_some_and(|c| c.is_ascii_alphabetic()) => {
                    solta(&mut nos, &mut texto);
                    nos.push(self.elemento()?);
                }
                Some('<') => {
                    return Err(erro(loc, "'<' solto no texto: escreva `&lt;` para o caractere."));
                }
                Some(c) => {
                    texto.push(c);
                    self.avanca();
                }
            }
        }
    }

    /// O texto de uma expressão até o `}` que a fecha, contando chaves e
    /// pulando strings. Devolve o texto e a posição do primeiro caractere.
    fn texto_ate_fecha_chave(&mut self, abertura: Loc) -> Result<(String, Loc), ParseError> {
        let inicio = self.loc();
        let mut s = String::new();
        let mut nivel = 0usize;
        loop {
            match self.atual() {
                None => return Err(erro(abertura, "`{` sem o `}` que o fecha.")),
                Some('}') if nivel == 0 => {
                    self.avanca();
                    return Ok((s, inicio));
                }
                Some(q @ ('"' | '\'')) => {
                    s.push(q);
                    self.avanca();
                    loop {
                        match self.avanca() {
                            None => return Err(erro(abertura, "string sem o fechamento dentro de `{...}`.")),
                            Some('\\') => {
                                s.push('\\');
                                if let Some(c) = self.avanca() {
                                    s.push(c);
                                }
                            }
                            Some(c) => {
                                s.push(c);
                                if c == q {
                                    break;
                                }
                            }
                        }
                    }
                }
                Some(c) => {
                    if c == '{' {
                        nivel += 1;
                    } else if c == '}' {
                        nivel -= 1;
                    }
                    s.push(c);
                    self.avanca();
                }
            }
        }
    }

    /// Lexa e parseia uma expressão do template. Os erros saem com a posição
    /// real no `.html`; a árvore, com a linha deslocada (ver o módulo).
    fn expressao(&self, texto: &str, inicio: Loc, abertura: Loc) -> Result<Exp, ParseError> {
        if texto.trim().is_empty() {
            return Err(erro(abertura, "`{}` vazio: falta a expressão."));
        }
        let lexa = |base: usize| -> Result<Vec<lexer::Token>, ParseError> {
            let mut tokens = lexer::lex(texto).map_err(|e| ParseError {
                message: e.message,
                loc: desloca(e.loc, inicio, 0),
            })?;
            for t in &mut tokens {
                t.loc = desloca(t.loc, inicio, base);
            }
            Ok(tokens)
        };
        parser::parse_expressao(&lexa(0)?)?;
        parser::parse_expressao(&lexa(BASE_DE_LINHA * (self.indice + 1))?)
    }

    /// O que começa com `{`.
    fn chave(&mut self) -> Result<Chave, ParseError> {
        let abertura = self.loc();
        self.avanca();
        let marca = self.atual();
        // `{#xs}` é a expressão `#xs` (o tamanho); só `{#se ` e `{#para `
        // abrem bloco. `:`, `/` e `@` não começam expressão nenhuma.
        let bloco_de_cerquilha = ["#se", "#para"].iter().any(|b| {
            self.comeca_com(b) && self.adiante(b.chars().count()).is_some_and(char::is_whitespace)
        });
        if matches!(marca, Some(':' | '/' | '@')) || (marca == Some('#') && bloco_de_cerquilha) {
            self.avanca();
            let palavra = self.nome();
            match (marca, palavra.as_str()) {
                (Some('#'), "se") => {
                    let (texto, inicio) = self.texto_ate_fecha_chave(abertura)?;
                    let cond = self.expressao(&texto, inicio, abertura)?;
                    return self.bloco_se(cond, abertura).map(Chave::No);
                }
                (Some('#'), "para") => return self.bloco_para(abertura).map(Chave::No),
                (Some(':'), "senao") => {
                    let (texto, inicio) = self.texto_ate_fecha_chave(abertura)?;
                    let resto = texto.trim_start();
                    if resto.is_empty() {
                        return Ok(Chave::Fim(Fim::Senao(None, abertura)));
                    }
                    let Some(cond) = resto.strip_prefix("se").filter(|r| r.starts_with(char::is_whitespace)) else {
                        return Err(erro(abertura, "depois de `{:senao` vem `}` ou `se <condição>}`."));
                    };
                    let pulados = texto.len() - cond.len();
                    let inicio = Loc { line: inicio.line, col: inicio.col + texto[..pulados].chars().count() };
                    let cond = self.expressao(cond, inicio, abertura)?;
                    return Ok(Chave::Fim(Fim::Senao(Some(cond), abertura)));
                }
                (Some('@'), "erro") => {
                    self.pula_espacos();
                    let campo = self.nome();
                    self.pula_espacos();
                    if campo.is_empty() || self.avanca() != Some('}') {
                        return Err(erro(abertura, "`{@erro campo}` leva o nome de um campo do formulário."));
                    }
                    let loc = Loc { line: abertura.line + BASE_DE_LINHA * (self.indice + 1), col: abertura.col };
                    return Ok(Chave::No(No::Erro { loc, campo }));
                }
                (Some(':'), "vazio") | (Some('/'), "se" | "para") | (Some('@'), "filhos") => {
                    self.pula_espacos();
                    if self.avanca() != Some('}') {
                        return Err(erro(abertura, format!("esperava `}}` logo depois de `{{{}{palavra}`.", marca.unwrap())));
                    }
                    return Ok(match (marca, palavra.as_str()) {
                        (Some(':'), _) => Chave::Fim(Fim::Vazio(abertura)),
                        (Some('/'), b) => Chave::Fim(Fim::FechaBloco(b.to_string(), abertura)),
                        _ => Chave::No(No::Filhos),
                    });
                }
                _ => {
                    return Err(erro(
                        abertura,
                        format!(
                            "`{{{}{palavra}` não existe: os blocos são `{{#se}}`, `{{:senao}}`, `{{/se}}`, \
                             `{{#para}}`, `{{:vazio}}`, `{{/para}}`, `{{@filhos}}` e `{{@erro campo}}`.",
                            marca.unwrap()
                        ),
                    ));
                }
            }
        }
        let (texto, inicio) = self.texto_ate_fecha_chave(abertura)?;
        Ok(Chave::No(No::Exp(self.expressao(&texto, inicio, abertura)?)))
    }

    fn bloco_se(&mut self, cond: Exp, abertura: Loc) -> Result<No, ParseError> {
        let mut ramos = Vec::new();
        let mut cond = cond;
        loop {
            let (nos, fim) = self.nos()?;
            match fim {
                Fim::Senao(Some(proxima), _) => {
                    ramos.push((cond, nos));
                    cond = proxima;
                }
                Fim::Senao(None, _) => {
                    ramos.push((cond, nos));
                    let (senao, fim) = self.nos()?;
                    return match fim {
                        Fim::FechaBloco(b, _) if b == "se" => Ok(No::Se { ramos, senao: Some(senao) }),
                        outro => Err(fim_inesperado(outro, abertura, "{/se}")),
                    };
                }
                Fim::FechaBloco(b, _) if b == "se" => {
                    ramos.push((cond, nos));
                    return Ok(No::Se { ramos, senao: None });
                }
                outro => return Err(fim_inesperado(outro, abertura, "{/se}")),
            }
        }
    }

    fn bloco_para(&mut self, abertura: Loc) -> Result<No, ParseError> {
        // `{#para x em xs}` ou `{#para k, v em m}`.
        let mut nomes = Vec::new();
        loop {
            self.pula_espacos();
            let loc = self.loc();
            let nome = self.nome();
            if nome.is_empty() || !nome.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
                return Err(erro(loc, "esperava o nome da variável do `{#para}`."));
            }
            let loc = Loc { line: loc.line + BASE_DE_LINHA * (self.indice + 1), col: loc.col };
            nomes.push(Decl { loc, name: nome, r#type: None, option: false });
            self.pula_espacos();
            if self.atual() == Some(',') {
                self.avanca();
                continue;
            }
            break;
        }
        let loc_em = self.loc();
        if self.nome() != "em" {
            return Err(erro(loc_em, "esperava `em` depois da variável do `{#para}`: `{#para x em xs}`."));
        }
        let (texto, inicio) = self.texto_ate_fecha_chave(abertura)?;
        let exp = self.expressao(&texto, inicio, abertura)?;
        let (corpo, fim) = self.nos()?;
        match fim {
            Fim::FechaBloco(b, _) if b == "para" => Ok(No::Para { nomes, exp, corpo, vazio: None }),
            Fim::Vazio(_) => {
                let (vazio, fim) = self.nos()?;
                match fim {
                    Fim::FechaBloco(b, _) if b == "para" => Ok(No::Para { nomes, exp, corpo, vazio: Some(vazio) }),
                    outro => Err(fim_inesperado(outro, abertura, "{/para}")),
                }
            }
            outro => Err(fim_inesperado(outro, abertura, "{/para}")),
        }
    }

    fn elemento(&mut self) -> Result<No, ParseError> {
        let loc = self.loc();
        self.avanca(); // `<`
        let tag = self.nome();
        let componente = tag.rsplit('.').next().is_some_and(|u| u.starts_with(|c: char| c.is_ascii_uppercase()));
        let tag_html = tag.to_ascii_lowercase();
        if !componente {
            if tag_html == "script" {
                return Err(erro(
                    loc,
                    "`<script>` no template não passa na CSP do servidor: o JavaScript do cliente vem \
                     das funções do componente.",
                ));
            }
            if tag_html == "style" {
                return Err(erro(
                    loc,
                    "`<style>` no template não passa na CSP do servidor: use `estilo \"arquivo.css\"` \
                     no componente.",
                ));
            }
        }
        let mut atributos: Vec<Atributo> = Vec::new();
        let auto_fechado;
        loop {
            self.pula_espacos();
            let aloc = self.loc();
            match self.atual() {
                None => return Err(erro(loc, format!("`<{tag}` sem o `>` que fecha a tag."))),
                Some('>') => {
                    self.avanca();
                    auto_fechado = false;
                    break;
                }
                Some('/') if self.adiante(1) == Some('>') => {
                    self.avanca();
                    self.avanca();
                    auto_fechado = true;
                    break;
                }
                _ => {}
            }
            let mut nome = String::new();
            while let Some(c) = self.atual().filter(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | '>' | '/' | '=' | '{')) {
                nome.push(c);
                self.avanca();
            }
            if nome.is_empty() {
                return Err(erro(aloc, format!("atributo malformado em `<{tag}>`.")));
            }
            if atributos.iter().any(|a| a.nome.eq_ignore_ascii_case(&nome)) {
                return Err(erro(aloc, format!("o atributo `{nome}` aparece duas vezes em `<{tag}>`.")));
            }
            let valor = if self.atual() == Some('=') {
                self.avanca();
                self.valor_de_atributo(&nome)?
            } else {
                Valor::Nenhum
            };
            atributos.push(Atributo { loc: aloc, nome, valor });
        }
        let vazio = !componente && VAZIOS.contains(&tag_html.as_str());
        let filhos = if auto_fechado || vazio {
            Vec::new()
        } else {
            let (filhos, fim) = self.nos()?;
            match fim {
                Fim::FechaTag(t, _) if t == tag => filhos,
                Fim::FechaTag(t, floc) => {
                    return Err(erro(
                        floc,
                        format!("`</{t}>` fecha o `<{tag}>` da linha {}: esperava `</{tag}>`.", loc.line),
                    ));
                }
                Fim::Eof => {
                    return Err(erro(loc, format!("`<{tag}>` sem o `</{tag}>` que o fecha.")));
                }
                outro => return Err(fim_inesperado(outro, loc, &format!("</{tag}>"))),
            }
        };
        if componente {
            let (modulo, nome) = match tag.rsplit_once('.') {
                Some((m, n)) => (Some(m.to_string()), n.to_string()),
                None => (None, tag.clone()),
            };
            let loc = Loc { line: loc.line + BASE_DE_LINHA * (self.indice + 1), col: loc.col };
            return Ok(No::Componente { loc, modulo, nome, atributos, filhos });
        }
        let loc = Loc { line: loc.line + BASE_DE_LINHA * (self.indice + 1), col: loc.col };
        Ok(No::Elemento { loc, tag, atributos, filhos, vazio })
    }

    fn valor_de_atributo(&mut self, nome: &str) -> Result<Valor, ParseError> {
        let loc = self.loc();
        match self.atual() {
            Some('{') => {
                self.avanca();
                let (texto, inicio) = self.texto_ate_fecha_chave(loc)?;
                Ok(Valor::Exp(self.expressao(&texto, inicio, loc)?))
            }
            Some(q @ ('"' | '\'')) => {
                self.avanca();
                let (partes, fim) = self.partes(q, nome, loc, false)?;
                debug_assert!(matches!(fim, FimDeParte::Aspa));
                Ok(Valor::Partes(partes))
            }
            _ => Err(erro(loc, format!("o valor de `{nome}` vai entre aspas ou entre chaves: `{nome}=\"...\"` ou `{nome}={{exp}}`."))),
        }
    }
}

enum Chave {
    No(No),
    Fim(Fim),
}

impl Leitor {
    /// As partes de um valor de atributo entre aspas `q`, até a aspa ou,
    /// dentro de um `{#se}`, até o `{:senao}` ou o `{/se}`.
    fn partes(&mut self, q: char, nome: &str, loc: Loc, dentro_de_se: bool) -> Result<(Vec<Parte>, FimDeParte), ParseError> {
        let mut partes = Vec::new();
        let mut texto = String::new();
        let fim = loop {
            let ploc = self.loc();
            match self.atual() {
                None => return Err(erro(loc, format!("o valor de `{nome}` não fecha a aspa."))),
                Some(c) if c == q => {
                    if dentro_de_se {
                        return Err(erro(ploc, format!("o `{{#se}}` no valor de `{nome}` não fecha antes da aspa: falta `{{/se}}`.")));
                    }
                    self.avanca();
                    break FimDeParte::Aspa;
                }
                Some('{') => {
                    if !texto.is_empty() {
                        partes.push(Parte::Texto(std::mem::take(&mut texto)));
                    }
                    let abre_se = self.comeca_com("{#se") && self.adiante(4).is_some_and(char::is_whitespace);
                    if abre_se {
                        for _ in 0..4 {
                            self.avanca();
                        }
                        let (t, inicio) = self.texto_ate_fecha_chave(ploc)?;
                        let mut cond = self.expressao(&t, inicio, ploc)?;
                        let mut ramos = Vec::new();
                        let senao = loop {
                            let (dentro, fim) = self.partes(q, nome, loc, true)?;
                            match fim {
                                FimDeParte::Senao(Some(proxima)) => {
                                    ramos.push((cond, dentro));
                                    cond = proxima;
                                }
                                FimDeParte::Senao(None) => {
                                    ramos.push((cond, dentro));
                                    let (senao, fim) = self.partes(q, nome, loc, true)?;
                                    if !matches!(fim, FimDeParte::FechaSe) {
                                        return Err(erro(ploc, "depois de `{:senao}` vem o `{/se}`."));
                                    }
                                    break Some(senao);
                                }
                                FimDeParte::FechaSe => {
                                    ramos.push((cond, dentro));
                                    break None;
                                }
                                FimDeParte::Aspa => unreachable!("`partes` dentro de `se` não para na aspa"),
                            }
                        };
                        partes.push(Parte::Se { ramos, senao });
                        continue;
                    }
                    if self.comeca_com("{:senao") || self.comeca_com("{/se}") {
                        if !dentro_de_se {
                            return Err(erro(ploc, "`{:senao}` e `{/se}` só existem depois de um `{#se}`."));
                        }
                        if self.comeca_com("{/se}") {
                            for _ in 0..5 {
                                self.avanca();
                            }
                            break FimDeParte::FechaSe;
                        }
                        for _ in 0.."{:senao".len() {
                            self.avanca();
                        }
                        let (t, inicio) = self.texto_ate_fecha_chave(ploc)?;
                        let resto = t.trim_start();
                        if resto.is_empty() {
                            break FimDeParte::Senao(None);
                        }
                        let Some(cond) = resto.strip_prefix("se").filter(|r| r.starts_with(char::is_whitespace)) else {
                            return Err(erro(ploc, "depois de `{:senao` vem `}` ou `se <condição>}`."));
                        };
                        let pulados = t.len() - cond.len();
                        let inicio = Loc { line: inicio.line, col: inicio.col + t[..pulados].chars().count() };
                        break FimDeParte::Senao(Some(self.expressao(cond, inicio, ploc)?));
                    }
                    if matches!(self.adiante(1), Some(':' | '/' | '@')) || self.comeca_com("{#para") {
                        return Err(erro(ploc, format!("no valor de `{nome}` só cabem `{{exp}}` e `{{#se}}`.")));
                    }
                    self.avanca();
                    let (t, inicio) = self.texto_ate_fecha_chave(ploc)?;
                    partes.push(Parte::Exp(self.expressao(&t, inicio, ploc)?));
                }
                Some(c) => {
                    texto.push(c);
                    self.avanca();
                }
            }
        };
        if !texto.is_empty() || (partes.is_empty() && !dentro_de_se) {
            partes.push(Parte::Texto(texto));
        }
        Ok((partes, fim))
    }
}

fn fim_inesperado(fim: Fim, abertura: Loc, esperado: &str) -> ParseError {
    match fim {
        Fim::Eof => erro(abertura, format!("este bloco não fecha: falta `{esperado}`.")),
        Fim::FechaTag(t, loc) => erro(loc, format!("`</{t}>` antes de `{esperado}`.")),
        Fim::Senao(_, loc) => erro(loc, format!("`{{:senao}}` não cabe aqui: esperava `{esperado}`.")),
        Fim::Vazio(loc) => erro(loc, format!("`{{:vazio}}` não cabe aqui: esperava `{esperado}`.")),
        Fim::FechaBloco(b, loc) => erro(loc, format!("`{{/{b}}}` não fecha este bloco: esperava `{esperado}`.")),
    }
}

/// A posição de um token lido de um trecho que começa em `inicio`, com
/// `base` somado à linha.
fn desloca(loc: Loc, inicio: Loc, base: usize) -> Loc {
    let col = if loc.line == 1 { loc.col + inicio.col - 1 } else { loc.col };
    Loc { line: loc.line + inicio.line - 1 + base, col }
}

// ---- O desaçúcar --------------------------------------------------------------

struct Gerador<'a> {
    componente: &'a Componente,
    contador: usize,
    /// O nome real do módulo e os apelidos dos imports (T140).
    modulo: &'a str,
    apelidos: &'a std::collections::HashMap<String, String>,
    template: &'a Path,
    usos: Vec<UsoDeComponente>,
    usa_ilha: bool,
    /// O template liga algum evento.
    interativo: bool,
    /// A classe de escopo do CSS do componente (T141), que todo elemento do
    /// template ganha, menos o `<head>` e o que vai dentro dele.
    escopo: Option<&'a str>,
    na_cabeca: bool,
    /// O `<form acao>` em que o gerador está (T163), e o `<select>` dentro
    /// dele.
    form: Option<FormAtual>,
    select: Option<String>,
    /// O `type` literal do elemento que está sendo aberto (T165), para o
    /// evento que recebe a caixa marcada.
    tipo_da_tag: Option<String>,
}

/// O `<form acao>` aberto: o nome da rota, a local com o caminho da `acao`
/// e os campos que já têm `{@erro}` escrito (os outros ganham um depois
/// do campo, se aparecem uma vez só).
#[derive(Clone)]
struct FormAtual {
    rota: String,
    acao: String,
    sem_erro_escrito: std::collections::HashSet<String>,
}

/// Os tipos de `<input>` que não são campos do record (botões).
const BOTOES: &[&str] = &["submit", "button", "reset", "image"];

/// O valor literal de um atributo (`nome="x"`), se for só texto.
fn literal_do_atributo<'a>(atributos: &'a [Atributo], nome: &str) -> Option<Option<&'a str>> {
    let a = atributos.iter().find(|a| a.nome.eq_ignore_ascii_case(nome))?;
    Some(match &a.valor {
        Valor::Partes(partes) => match partes.as_slice() {
            [] => Some(""),
            [Parte::Texto(t)] => Some(t.as_str()),
            _ => None,
        },
        Valor::Nenhum => Some(""),
        Valor::Exp(_) => None,
    })
}

/// O que um `<form acao>` leva dentro: os campos com `name` literal, quantas
/// vezes cada um aparece, os `{@erro}` escritos e se o formulário é todo
/// conhecido (sem `name={...}`, `{@filhos}` nem componente).
#[derive(Default)]
struct VarreduraDoFormulario {
    campos: Vec<String>,
    vezes: std::collections::HashMap<String, usize>,
    erros: std::collections::HashSet<String>,
    completo: bool,
}

fn varre_formulario(nos: &[No], v: &mut VarreduraDoFormulario) {
    for no in nos {
        match no {
            No::Elemento { tag, atributos, filhos, .. } => {
                let tag = tag.to_ascii_lowercase();
                if matches!(tag.as_str(), "input" | "select" | "textarea") {
                    let tipo = literal_do_atributo(atributos, "type").flatten().unwrap_or("").to_ascii_lowercase();
                    match literal_do_atributo(atributos, "name") {
                        _ if BOTOES.contains(&tipo.as_str()) => {}
                        Some(Some(n)) if !n.is_empty() && !n.starts_with('_') => {
                            if !v.campos.iter().any(|c| c == n) {
                                v.campos.push(n.to_string());
                            }
                            *v.vezes.entry(n.to_string()).or_default() += 1;
                        }
                        Some(None) => v.completo = false,
                        _ => {}
                    }
                }
                varre_formulario(filhos, v);
            }
            No::Erro { campo, .. } => {
                v.erros.insert(campo.clone());
            }
            No::Componente { .. } | No::Filhos => v.completo = false,
            No::Se { ramos, senao } => {
                for (_, nos) in ramos {
                    varre_formulario(nos, v);
                }
                if let Some(nos) = senao {
                    varre_formulario(nos, v);
                }
            }
            No::Para { corpo, vazio, .. } => {
                let antes = v.vezes.clone();
                varre_formulario(corpo, v);
                // T183: o campo de um laço sai várias vezes: um `{@erro}`
                // depois de cada um repetiria o `id` dele.
                for (campo, n) in &mut v.vezes {
                    if antes.get(campo) != Some(n) {
                        *n += 1;
                    }
                }
                if let Some(nos) = vazio {
                    varre_formulario(nos, v);
                }
            }
            No::Texto(_) | No::Exp(_) => {}
        }
    }
}

fn s(loc: Loc, texto: &str) -> Exp {
    Exp::ExpString { loc, value: texto.to_string() }
}

fn var(loc: Loc, nome: &str) -> Exp {
    Exp::ExpVar { loc, var: Box::new(Var::VarName { loc, name: nome.to_string() }) }
}

fn chama(loc: Loc, funcao: Exp, args: Vec<Exp>) -> Exp {
    Exp::ExpCall { loc, exp: Box::new(funcao), args: Args::ArgsFunc { loc, args } }
}

/// `exp .. ""`: converte integer e float em texto, como no `print`.
fn como_texto(exp: Exp) -> Exp {
    let loc = exp_loc(&exp);
    Exp::ExpConcat { loc, exps: vec![exp, s(loc, "")] }
}

fn exp_loc(e: &Exp) -> Loc {
    match e {
        Exp::ExpNil { loc }
        | Exp::ExpBool { loc, .. }
        | Exp::ExpInteger { loc, .. }
        | Exp::ExpFloat { loc, .. }
        | Exp::ExpString { loc, .. }
        | Exp::ExpInitList { loc, .. }
        | Exp::ExpCall { loc, .. }
        | Exp::ExpVar { loc, .. }
        | Exp::ExpUnop { loc, .. }
        | Exp::ExpConcat { loc, .. }
        | Exp::ExpBinop { loc, .. }
        | Exp::ExpCast { loc, .. }
        | Exp::ExpAdjust { loc, .. }
        | Exp::ExpExtra { loc, .. }
        | Exp::ExpMatch { loc, .. } => *loc,
    }
}

/// Junta os trechos de texto fixo seguidos num push só.
struct Saida {
    alvo: String,
    stats: Vec<Stat>,
    pendente: String,
}

impl Saida {
    fn nova(alvo: &str) -> Saida {
        Saida { alvo: alvo.to_string(), stats: Vec::new(), pendente: String::new() }
    }

    fn texto(&mut self, t: &str) {
        self.pendente.push_str(t);
    }

    fn solta(&mut self) {
        if !self.pendente.is_empty() {
            let t = std::mem::take(&mut self.pendente);
            self.push(s(Loc { line: 1, col: 1 }, &t));
        }
    }

    /// `alvo[#alvo + 1] = exp`.
    fn push(&mut self, exp: Exp) {
        let loc = exp_loc(&exp);
        let alvo = var(loc, &self.alvo);
        let proximo = Exp::ExpBinop {
            loc,
            lhs: Box::new(Exp::ExpUnop { loc, op: "#".to_string(), exp: Box::new(alvo.clone()) }),
            op: "+".to_string(),
            rhs: Box::new(Exp::ExpInteger { loc, value: 1 }),
        };
        self.stats.push(Stat::StatAssign {
            loc,
            vars: vec![Var::VarBracket { loc, exp1: Box::new(alvo), exp2: Box::new(proximo) }],
            exps: vec![exp],
        });
    }

    fn exp(&mut self, exp: Exp) {
        self.solta();
        self.push(exp);
    }

    fn stat(&mut self, stat: Stat) {
        self.solta();
        self.stats.push(stat);
    }

    fn fecha(mut self) -> Vec<Stat> {
        self.solta();
        self.stats
    }
}

fn bloco(loc: Loc, stats: Vec<Stat>) -> Stat {
    Stat::StatBlock { loc, stats }
}

impl Gerador<'_> {
    fn reescreve(&self, exp: Exp) -> Result<Exp, ParseError> {
        parser::reescreve_no_componente(self.componente, exp)
    }

    fn novo_nome(&mut self, prefixo: &str) -> String {
        self.contador += 1;
        format!("titan_{prefixo}_{}", self.contador)
    }

    fn gera(&mut self, nos: &[No]) -> Result<Vec<TopLevel>, ParseError> {
        let c = self.componente;
        let mut saida = Saida::nova("titan_partes");
        self.nos(nos, &mut saida)?;
        let loc = c.loc;
        let mut corpo = vec![Stat::StatDecl {
            loc,
            decls: vec![Decl {
                loc,
                name: "titan_partes".to_string(),
                r#type: Some(Type::TypeArray { loc, subtype: Box::new(Type::TypeString { loc }) }),
                option: false,
            }],
            exps: vec![Exp::ExpInitList { loc, fields: Vec::new() }],
        }];
        corpo.extend(saida.fecha());
        corpo.push(Stat::StatReturn {
            loc,
            exps: vec![chama(loc, var(loc, "titan_junta"), vec![var(loc, "titan_partes")])],
        });
        let filhos = |loc| Decl {
            loc,
            name: "titan_filhos".to_string(),
            r#type: Some(Type::TypeString { loc }),
            option: false,
        };
        let metodo = TopLevel::TopLevelMethod {
            loc,
            class: c.instancia.clone(),
            name: "titan_visao".to_string(),
            params: vec![filhos(loc)],
            rettypes: vec![Type::TypeString { loc }],
            block: bloco(loc, corpo),
        };
        // `titan_render_<nome>(props, filhos)`: o que um template chama para
        // desenhar outro componente, e o servidor para a página.
        let instancia = |loc| Exp::ExpVar {
            loc,
            var: Box::new(Var::VarDot { loc, exp: Box::new(var(loc, &c.instancia)), name: "novo".to_string() }),
        };
        let render = TopLevel::TopLevelFunc {
            loc,
            islocal: false,
            name: Componente::nome_do_render(&c.nome),
            params: vec![
                Decl {
                    loc,
                    name: "props".to_string(),
                    r#type: Some(Type::TypeName { loc, name: c.nome.clone() }),
                    option: false,
                },
                filhos(loc),
            ],
            rettypes: vec![Type::TypeString { loc }],
            block: bloco(
                loc,
                vec![
                    Stat::StatDecl {
                        loc,
                        decls: vec![Decl { loc, name: "titan_instancia".to_string(), r#type: None, option: false }],
                        exps: vec![chama(loc, instancia(loc), vec![var(loc, "props")])],
                    },
                    Stat::StatReturn {
                        loc,
                        exps: vec![Exp::ExpCall {
                            loc,
                            exp: Box::new(var(loc, "titan_instancia")),
                            args: Args::ArgsMethod {
                                loc,
                                method: "titan_visao".to_string(),
                                args: vec![var(loc, "titan_filhos")],
                            },
                        }],
                    },
                ],
            ),
        };
        Ok(vec![metodo, render])
    }

    fn nos(&mut self, nos: &[No], saida: &mut Saida) -> Result<(), ParseError> {
        for no in nos {
            self.no(no, saida)?;
        }
        Ok(())
    }

    fn no(&mut self, no: &No, saida: &mut Saida) -> Result<(), ParseError> {
        match no {
            No::Texto(t) => saida.texto(t),
            No::Exp(e) => {
                let e = self.reescreve(e.clone())?;
                let loc = exp_loc(&e);
                saida.exp(chama(loc, var(loc, "titan_html"), vec![como_texto(e)]));
            }
            No::Filhos => {
                saida.exp(var(Loc { line: 1, col: 1 }, "titan_filhos"));
            }
            No::Elemento { loc, tag, atributos, filhos, vazio } => {
                let tag_min = tag.to_ascii_lowercase();
                if tag_min == "form" && atributos.iter().any(|a| a.nome.eq_ignore_ascii_case("acao")) {
                    return self.formulario(*loc, tag, atributos, filhos, saida);
                }
                if self.form.is_some() {
                    if tag_min == "form" {
                        return Err(erro(*loc, "`<form>` dentro de um `<form acao>`: o HTML não deixa um formulário dentro de outro."));
                    }
                    let tipo = literal_do_atributo(atributos, "type").flatten().unwrap_or("").to_ascii_lowercase();
                    if matches!(tag_min.as_str(), "input" | "select" | "textarea")
                        && !BOTOES.contains(&tipo.as_str())
                        && let Some(Some(nome)) = literal_do_atributo(atributos, "name")
                        && !nome.is_empty()
                        && !nome.starts_with('_')
                    {
                        let nome = nome.to_string();
                        return self.campo_do_formulario(*loc, tag, atributos, filhos, &nome, saida);
                    }
                    if tag_min == "option"
                        && let Some(campo) = self.select.clone()
                    {
                        return self.opcao(*loc, tag, atributos, filhos, &campo, saida);
                    }
                }
                self.abre_tag(tag, atributos, &[], saida)?;
                saida.texto(">");
                if !vazio {
                    self.filhos_e_fecha(tag, filhos, saida)?;
                }
            }
            No::Erro { loc, campo } => {
                let Some(form) = self.form.clone() else {
                    return Err(erro(*loc, "`{@erro campo}` só vale dentro de um `<form acao={rota(...)}>`."));
                };
                let escopo = self.escopo.unwrap_or_default();
                saida.exp(self.chamada_do_formulario(*loc, "erro", &form, vec![s(*loc, campo), s(*loc, escopo)]));
            }
            No::Componente { loc, modulo, nome, atributos, filhos } => {
                self.componente(*loc, modulo.as_deref(), nome, atributos, filhos, saida)?;
            }
            No::Se { ramos, senao } => {
                let mut thens = Vec::new();
                for (cond, nos) in ramos {
                    let cond = self.reescreve(cond.clone())?;
                    let loc = exp_loc(&cond);
                    let mut dentro = Saida::nova(&saida.alvo);
                    self.nos(nos, &mut dentro)?;
                    thens.push(Then { loc, condition: cond, block: bloco(loc, dentro.fecha()) });
                }
                let loc = thens[0].loc;
                let elsestat = match senao {
                    Some(nos) => {
                        let mut dentro = Saida::nova(&saida.alvo);
                        self.nos(nos, &mut dentro)?;
                        Some(Box::new(bloco(loc, dentro.fecha())))
                    }
                    None => None,
                };
                saida.stat(Stat::StatIf { loc, thens, elsestat });
            }
            No::Para { nomes, exp, corpo, vazio } => {
                for d in nomes {
                    parser::confere_nome_no_componente(self.componente, d)?;
                }
                let exp = self.reescreve(exp.clone())?;
                let loc = exp_loc(&exp);
                // A lista vai para uma local antes: o corpo pode chamar uma
                // função do componente, que empresta a instância inteira.
                let lista = self.novo_nome("lista");
                saida.stat(Stat::StatDecl {
                    loc,
                    decls: vec![Decl { loc, name: lista.clone(), r#type: None, option: false }],
                    exps: vec![exp],
                });
                let mut dentro = Saida::nova(&saida.alvo);
                self.nos(corpo, &mut dentro)?;
                let laco = Stat::StatForIn {
                    loc,
                    decls: nomes.clone(),
                    exp: Box::new(var(loc, &lista)),
                    block: Box::new(bloco(loc, dentro.fecha())),
                };
                match vazio {
                    None => saida.stat(laco),
                    Some(nos) => {
                        let mut quando_vazio = Saida::nova(&saida.alvo);
                        self.nos(nos, &mut quando_vazio)?;
                        let e_vazio = Exp::ExpBinop {
                            loc,
                            lhs: Box::new(Exp::ExpUnop { loc, op: "#".to_string(), exp: Box::new(var(loc, &lista)) }),
                            op: "==".to_string(),
                            rhs: Box::new(Exp::ExpInteger { loc, value: 0 }),
                        };
                        saida.stat(Stat::StatIf {
                            loc,
                            thens: vec![Then { loc, condition: e_vazio, block: bloco(loc, quando_vazio.fecha()) }],
                            elsestat: Some(Box::new(bloco(loc, vec![laco]))),
                        });
                    }
                }
            }
        }
        Ok(())
    }

    /// `<tag` e os atributos (menos os de `pular`), com a classe de escopo
    /// (T141). Quem chama fecha com `>`.
    fn abre_tag(&mut self, tag: &str, atributos: &[Atributo], pular: &[&str], saida: &mut Saida) -> Result<(), ParseError> {
        let cabeca = tag.eq_ignore_ascii_case("head");
        let classe = self.escopo.filter(|_| !self.na_cabeca && !cabeca);
        self.tipo_da_tag = literal_do_atributo(atributos, "type").flatten().map(str::to_ascii_lowercase);
        saida.texto(&format!("<{tag}"));
        let mut tem_classe = false;
        for a in atributos.iter().filter(|a| !pular.iter().any(|p| a.nome.eq_ignore_ascii_case(p))) {
            match classe {
                // `class` do template, com a classe de escopo no fim.
                Some(classe) if a.nome.eq_ignore_ascii_case("class") => {
                    tem_classe = true;
                    let valor = match &a.valor {
                        Valor::Nenhum => Valor::Partes(vec![Parte::Texto(classe.to_string())]),
                        Valor::Partes(partes) => {
                            let mut partes = partes.clone();
                            partes.push(Parte::Texto(format!(" {classe}")));
                            Valor::Partes(partes)
                        }
                        Valor::Exp(e) => {
                            Valor::Partes(vec![Parte::Exp(e.clone()), Parte::Texto(format!(" {classe}"))])
                        }
                    };
                    self.atributo(tag, &Atributo { loc: a.loc, nome: a.nome.clone(), valor }, saida)?;
                }
                _ => self.atributo(tag, a, saida)?,
            }
        }
        if let Some(classe) = classe
            && !tem_classe
        {
            saida.texto(&format!(" class=\"{classe}\""));
        }
        Ok(())
    }

    /// Os filhos de um elemento já aberto, e `</tag>`.
    fn filhos_e_fecha(&mut self, tag: &str, filhos: &[No], saida: &mut Saida) -> Result<(), ParseError> {
        let antes = self.na_cabeca;
        self.na_cabeca |= tag.eq_ignore_ascii_case("head");
        self.nos(filhos, saida)?;
        self.na_cabeca = antes;
        saida.texto(&format!("</{tag}>"));
        Ok(())
    }

    /// `titan_formulario("parte", "rota", acao, resto...)` (T163).
    fn chamada_do_formulario(&self, loc: Loc, parte: &str, form: &FormAtual, resto: Vec<Exp>) -> Exp {
        let mut args = vec![s(loc, parte), s(loc, &form.rota), var(loc, &form.acao)];
        args.extend(resto);
        chama(loc, var(loc, "titan_formulario"), args)
    }

    /// `<form acao={rota("nome", args)}>` (T163): o `action` e o `method` da
    /// rota, os campos ocultos (`_metodo`, `_csrf`, `_volta`) e, dentro, os
    /// campos conferidos contra o record da rota.
    fn formulario(&mut self, loc: Loc, tag: &str, atributos: &[Atributo], filhos: &[No], saida: &mut Saida) -> Result<(), ParseError> {
        if self.form.is_some() {
            return Err(erro(loc, "`<form>` dentro de um `<form acao>`: o HTML não deixa um formulário dentro de outro."));
        }
        for a in atributos {
            if a.nome.eq_ignore_ascii_case("method") || a.nome.eq_ignore_ascii_case("action") {
                return Err(erro(
                    a.loc,
                    format!(
                        "`{}` num `<form acao>`: o `action` e o `method` saem da rota de `acao` (um \
                         `put` ou `delete` vai por POST com o `_metodo`).",
                        a.nome
                    ),
                ));
            }
            if a.nome.eq_ignore_ascii_case("enctype") {
                return Err(erro(
                    a.loc,
                    "`enctype` num `<form acao>`: ele sai do record da rota de `acao` (com um campo \
                     web.Arquivo, é `multipart/form-data`).",
                ));
            }
        }
        let acao = atributos.iter().find(|a| a.nome.eq_ignore_ascii_case("acao")).expect("quem chama confere");
        let chamada = match &acao.valor {
            Valor::Exp(e @ Exp::ExpCall { exp, args: Args::ArgsFunc { args, .. }, .. }) => match (exp.as_ref(), args.first()) {
                (Exp::ExpVar { var: v, .. }, Some(Exp::ExpString { value, .. }))
                    if matches!(v.as_ref(), Var::VarName { name, .. } if name == "rota") =>
                {
                    Some((value.clone(), e.clone()))
                }
                _ => None,
            },
            _ => None,
        };
        let Some((rota, exp)) = chamada else {
            return Err(erro(
                acao.loc,
                "`acao` recebe a rota do envio, pelo nome: `acao={rota(\"produtos.cria\")}` (com os \
                 parâmetros do caminho depois do nome).",
            ));
        };
        let exp = self.reescreve(exp)?;
        let eloc = exp_loc(&exp);
        let local = self.novo_nome("acao");
        saida.stat(Stat::StatDecl {
            loc: eloc,
            decls: vec![Decl { loc: eloc, name: local.clone(), r#type: None, option: false }],
            exps: vec![exp],
        });
        let mut v = VarreduraDoFormulario { completo: true, ..VarreduraDoFormulario::default() };
        varre_formulario(filhos, &mut v);
        let form = FormAtual {
            rota,
            acao: local,
            sem_erro_escrito: v.campos.iter().filter(|c| !v.erros.contains(*c) && v.vezes.get(*c) == Some(&1)).cloned().collect(),
        };
        self.abre_tag(tag, atributos, &["acao"], saida)?;
        saida.texto(" action=\"");
        saida.exp(chama(eloc, var(eloc, "titan_html"), vec![var(eloc, &form.acao)]));
        saida.texto("\"");
        let mut resto = vec![s(loc, &self.componente.nome), s(loc, if v.completo { "1" } else { "0" })];
        resto.extend(v.campos.iter().map(|c| s(loc, c)));
        saida.exp(self.chamada_do_formulario(loc, "abre", &form, resto));
        self.form = Some(form);
        let r = self.nos(filhos, saida);
        self.form = None;
        r?;
        saida.texto(&format!("</{tag}>"));
        Ok(())
    }

    /// O `value` que o autor escreveu, como texto.
    fn valor_como_texto(&self, a: &Atributo) -> Result<Exp, ParseError> {
        Ok(match &a.valor {
            Valor::Nenhum => s(a.loc, ""),
            Valor::Exp(e) => como_texto(self.reescreve(e.clone())?),
            Valor::Partes(partes) => {
                let mut exps = Vec::new();
                for p in partes {
                    exps.push(match p {
                        Parte::Texto(t) => s(a.loc, t),
                        Parte::Exp(e) => como_texto(self.reescreve(e.clone())?),
                        Parte::Se { .. } => {
                            return Err(erro(
                                a.loc,
                                "`{#se}` no `value` de um campo de formulário: calcule o valor numa função do componente.",
                            ));
                        }
                    });
                }
                match exps.len() {
                    0 => s(a.loc, ""),
                    1 => exps.remove(0),
                    _ => Exp::ExpConcat { loc: exp_loc(&exps[0]), exps },
                }
            }
        })
    }

    /// Um `<input>`, `<select>` ou `<textarea>` com `name` literal dentro de
    /// um `<form acao>` (T163): os atributos que saem do tipo e das regras,
    /// e o que volta depois de um envio que falhou.
    fn campo_do_formulario(
        &mut self,
        loc: Loc,
        tag: &str,
        atributos: &[Atributo],
        filhos: &[No],
        nome: &str,
        saida: &mut Saida,
    ) -> Result<(), ParseError> {
        let form = self.form.clone().expect("quem chama confere");
        let tag_min = tag.to_ascii_lowercase();
        let tipo_escrito = literal_do_atributo(atributos, "type").flatten().unwrap_or("").to_ascii_lowercase();
        let mut escritos: Vec<String> = atributos.iter().map(|a| a.nome.to_ascii_lowercase()).collect();
        let valor = atributos.iter().find(|a| a.nome.eq_ignore_ascii_case("value"));
        let valor_literal = match literal_do_atributo(atributos, "value") {
            None => "on",
            Some(Some(v)) => v,
            Some(None) => "",
        }
        .to_string();
        let com_valor = tag_min == "input" && valor.is_some();
        // T182: o `checked` do autor, ou um valor que só se sabe na hora: a
        // marca é calculada como a das opções.
        let com_marca = tag_min == "input"
            && (escritos.iter().any(|e| e == "checked")
                || (matches!(tipo_escrito.as_str(), "checkbox" | "radio")
                    && matches!(literal_do_atributo(atributos, "value"), Some(None))));
        let mut pular: Vec<&str> = Vec::new();
        if com_valor {
            pular.push("value");
        }
        if com_marca {
            pular.push("checked");
        }
        self.abre_tag(tag, atributos, &pular, saida)?;
        if com_marca {
            let do_valor = match valor {
                Some(a) => self.valor_como_texto(a)?,
                None => s(loc, "on"),
            };
            let autor = self.marca_do_autor(loc, atributos, "checked")?;
            saida.exp(self.chamada_do_formulario(loc, "marca", &form, vec![s(loc, nome), s(loc, "checked"), do_valor, autor]));
            if !escritos.iter().any(|e| e == "checked") {
                escritos.push("checked".to_string());
            }
        }
        if com_valor && let Some(a) = valor {
            let autor = self.valor_como_texto(a)?;
            let chamada = self.chamada_do_formulario(loc, "valor", &form, vec![s(loc, nome), s(loc, &tipo_escrito), autor]);
            saida.texto(" value=\"");
            saida.exp(chama(loc, var(loc, "titan_html"), vec![chamada]));
            saida.texto("\"");
        }
        saida.exp(self.chamada_do_formulario(
            loc,
            "campo",
            &form,
            vec![s(loc, nome), s(loc, &tag_min), s(loc, &tipo_escrito), s(loc, &escritos.join(" ")), s(loc, &valor_literal)],
        ));
        saida.texto(">");
        match tag_min.as_str() {
            "textarea" => {
                // Depois de um envio que falhou, o texto enviado no lugar do
                // do autor.
                let reenvia = self.chamada_do_formulario(loc, "reenvia", &form, vec![s(loc, nome)]);
                let enviado = self.chamada_do_formulario(loc, "enviado", &form, vec![s(loc, nome)]);
                let mut com_enviado = Saida::nova(&saida.alvo);
                com_enviado.exp(chama(loc, var(loc, "titan_html"), vec![enviado]));
                let mut do_autor = Saida::nova(&saida.alvo);
                self.nos(filhos, &mut do_autor)?;
                saida.stat(Stat::StatIf {
                    loc,
                    thens: vec![Then { loc, condition: reenvia, block: bloco(loc, com_enviado.fecha()) }],
                    elsestat: Some(Box::new(bloco(loc, do_autor.fecha()))),
                });
                saida.texto(&format!("</{tag}>"));
            }
            "select" => {
                let antes = self.select.replace(nome.to_string());
                let r = self.filhos_e_fecha(tag, filhos, saida);
                self.select = antes;
                r?;
            }
            _ => {}
        }
        // O campo sem `{@erro}` escrito ganha um logo depois.
        if form.sem_erro_escrito.contains(nome) {
            let escopo = self.escopo.unwrap_or_default();
            saida.exp(self.chamada_do_formulario(loc, "erro", &form, vec![s(loc, nome), s(loc, escopo)]));
        }
        Ok(())
    }

    /// O `selected` ou o `checked` que o autor escreveu, como boolean.
    fn marca_do_autor(&self, loc: Loc, atributos: &[Atributo], nome: &str) -> Result<Exp, ParseError> {
        Ok(match atributos.iter().find(|a| a.nome.eq_ignore_ascii_case(nome)) {
            None => Exp::ExpBool { loc, value: false },
            Some(Atributo { valor: Valor::Exp(e), .. }) => self.reescreve(e.clone())?,
            Some(a) => Exp::ExpBool { loc: a.loc, value: true },
        })
    }

    /// Uma `<option>` dentro de um `<select>` de formulário: ` selected` na
    /// que o autor disse, ou na que foi enviada.
    fn opcao(&mut self, loc: Loc, tag: &str, atributos: &[Atributo], filhos: &[No], campo: &str, saida: &mut Saida) -> Result<(), ParseError> {
        let form = self.form.clone().expect("quem chama confere");
        let valor = match literal_do_atributo(atributos, "value") {
            Some(Some(v)) => Some(s(loc, v)),
            Some(None) => match atributos.iter().find(|a| a.nome.eq_ignore_ascii_case("value")) {
                Some(a) => Some(self.valor_como_texto(a)?),
                None => None,
            },
            // Sem `value`, o valor é o texto da opção.
            None => match filhos {
                [] => Some(s(loc, "")),
                [No::Texto(t)] => Some(s(loc, t.trim())),
                [No::Exp(e)] => Some(como_texto(self.reescreve(e.clone())?)),
                _ => None,
            },
        };
        self.abre_tag(tag, atributos, if valor.is_some() { &["selected"] } else { &[] }, saida)?;
        if let Some(valor) = valor {
            let autor = self.marca_do_autor(loc, atributos, "selected")?;
            saida.exp(self.chamada_do_formulario(loc, "marca", &form, vec![s(loc, campo), s(loc, "selected"), valor, autor]));
        }
        saida.texto(">");
        self.filhos_e_fecha(tag, filhos, saida)
    }

    fn atributo(&mut self, tag: &str, a: &Atributo, saida: &mut Saida) -> Result<(), ParseError> {
        let nome_min = a.nome.to_ascii_lowercase();
        let loc_real = a.loc;
        if nome_min == "style" {
            return Err(erro(
                loc_real,
                "o atributo `style` não passa na CSP do servidor: use classes e o `estilo` do componente.",
            ));
        }
        if let Some(evento) = nome_min.strip_prefix("on") {
            // Evento: só `onclick={funcao}`, que vira `data-t-click="funcao"`
            // (ou `"funcao:valor"` e `"funcao:marcada"`, T165)
            // (o runtime do cliente liga; nada de JavaScript inline).
            let funcao = match &a.valor {
                Valor::Exp(Exp::ExpVar { var, .. }) => match var.as_ref() {
                    Var::VarName { name, loc } => Some((name.clone(), *loc)),
                    _ => None,
                },
                _ => None,
            };
            let Some((funcao, floc)) = funcao.filter(|(f, _)| self.componente.funcoes.contains(f)) else {
                return Err(erro(
                    loc_real,
                    format!(
                        "o evento `{}` recebe o nome de uma função do componente '{}', entre chaves \
                         (`{}={{funcao}}`): JavaScript inline não passa na CSP.",
                        a.nome, self.componente.nome, a.nome
                    ),
                ));
            };
            if evento.is_empty() || !evento.chars().all(|c| c.is_ascii_lowercase()) {
                return Err(erro(loc_real, format!("evento desconhecido: `{}`.", a.nome)));
            }
            // T165: a função recebe nada, o valor do campo ou a caixa
            // marcada, pelo tipo do parâmetro.
            let parametros = self.componente.assinaturas.get(&funcao).map(Vec::as_slice).unwrap_or_default();
            let tag_min = tag.to_ascii_lowercase();
            let argumento = match parametros {
                [] => None,
                [Decl { r#type: Some(Type::TypeString { .. }), option: false, .. }] => {
                    if !matches!(tag_min.as_str(), "input" | "select" | "textarea") {
                        return Err(erro(
                            loc_real,
                            format!(
                                "`{funcao}` recebe o valor do campo (`string`), e `<{tag}>` não tem valor: o \
                                 evento com valor vale em `<input>`, `<select>` e `<textarea>`."
                            ),
                        ));
                    }
                    Some(("valor", s(floc, "")))
                }
                [Decl { r#type: Some(Type::TypeBoolean { .. }), option: false, .. }] => {
                    if tag_min != "input" || !matches!(self.tipo_da_tag.as_deref(), Some("checkbox" | "radio")) {
                        return Err(erro(
                            loc_real,
                            format!(
                                "`{funcao}` recebe a caixa marcada (`boolean`): o evento vale num \
                                 `<input type=\"checkbox\">` ou `type=\"radio\"`, com o `type` escrito."
                            ),
                        ));
                    }
                    Some(("marcada", Exp::ExpBool { loc: floc, value: false }))
                }
                _ => {
                    return Err(erro(
                        loc_real,
                        format!(
                            "a função `{funcao}` de um evento recebe nada, o valor do campo (`valor: string`) \
                             ou a caixa marcada (`marcada: boolean`)."
                        ),
                    ));
                }
            };
            match &argumento {
                Some((tipo, _)) => saida.texto(&format!(" data-t-{evento}=\"{funcao}:{tipo}\"")),
                None => saida.texto(&format!(" data-t-{evento}=\"{funcao}\"")),
            }
            self.interativo = true;
            // A chamada, num `if false`, só para o checker conferir que a
            // função existe e recebe o que o evento passa.
            let chamada = Exp::ExpCall {
                loc: floc,
                exp: Box::new(var(floc, "self")),
                args: Args::ArgsMethod { loc: floc, method: funcao, args: argumento.into_iter().map(|(_, e)| e).collect() },
            };
            saida.stat(Stat::StatIf {
                loc: floc,
                thens: vec![Then {
                    loc: floc,
                    condition: Exp::ExpBool { loc: floc, value: false },
                    block: bloco(floc, vec![Stat::StatCall { loc: floc, callexp: chamada }]),
                }],
                elsestat: None,
            });
            return Ok(());
        }
        let _ = tag;
        match &a.valor {
            Valor::Nenhum => saida.texto(&format!(" {}", a.nome)),
            Valor::Exp(e) if BOOLEANOS.contains(&nome_min.as_str()) => {
                // `disabled={x}`: o atributo aparece se `x` for verdadeiro.
                let e = self.reescreve(e.clone())?;
                let loc = exp_loc(&e);
                let mut dentro = Saida::nova(&saida.alvo);
                dentro.texto(&format!(" {}", a.nome));
                saida.stat(Stat::StatIf {
                    loc,
                    thens: vec![Then { loc, condition: e, block: bloco(loc, dentro.fecha()) }],
                    elsestat: None,
                });
            }
            Valor::Exp(e) if ARIA_BOOLEANOS.contains(&nome_min.as_str()) => {
                // `aria-pressed={x}`: `"true"` ou `"false"`.
                let e = self.reescreve(e.clone())?;
                let loc = exp_loc(&e);
                let ramo = |valor: &str| {
                    let mut dentro = Saida::nova(&saida.alvo);
                    dentro.texto(&format!(" {}=\"{valor}\"", a.nome));
                    bloco(loc, dentro.fecha())
                };
                let (sim, nao) = (ramo("true"), ramo("false"));
                saida.stat(Stat::StatIf {
                    loc,
                    thens: vec![Then { loc, condition: e, block: sim }],
                    elsestat: Some(Box::new(nao)),
                });
            }
            Valor::Exp(e) => {
                let e = self.reescreve(e.clone())?;
                let mut valor = como_texto(e);
                if DE_URL.contains(&nome_min.as_str()) {
                    let loc = exp_loc(&valor);
                    valor = chama(loc, var(loc, "titan_url"), vec![valor]);
                }
                let loc = exp_loc(&valor);
                saida.texto(&format!(" {}=\"", a.nome));
                saida.exp(chama(loc, var(loc, "titan_html"), vec![valor]));
                saida.texto("\"");
            }
            Valor::Partes(partes) => {
                // O esquema de um URL que começa com texto fixo (`/t/{id}`,
                // `https://...`) foi o autor quem escreveu; um URL que
                // começa com dado passa inteiro por `titan_url`.
                let tem_bloco = partes.iter().any(|p| matches!(p, Parte::Se { .. }));
                let comeca_com_dado = matches!(partes.first(), Some(Parte::Exp(_) | Parte::Se { .. }));
                if tem_bloco && DE_URL.contains(&nome_min.as_str()) {
                    return Err(erro(
                        loc_real,
                        format!("`{{#se}}` no valor de `{}`, que é um URL: calcule o URL numa função do componente.", a.nome),
                    ));
                }
                if DE_URL.contains(&nome_min.as_str()) && comeca_com_dado {
                    let mut exps = Vec::new();
                    for p in partes {
                        exps.push(match p {
                            Parte::Texto(t) => s(loc_real, t),
                            Parte::Exp(e) => como_texto(self.reescreve(e.clone())?),
                            Parte::Se { .. } => unreachable!("recusado acima"),
                        });
                    }
                    let loc = exp_loc(&exps[0]);
                    let valor = chama(loc, var(loc, "titan_url"), vec![Exp::ExpConcat { loc, exps }]);
                    saida.texto(&format!(" {}=\"", a.nome));
                    saida.exp(chama(loc, var(loc, "titan_html"), vec![valor]));
                    saida.texto("\"");
                } else {
                    saida.texto(&format!(" {}=\"", a.nome));
                    self.partes(partes, saida)?;
                    saida.texto("\"");
                }
            }
        }
        Ok(())
    }

    /// As partes de um valor de atributo, escapadas, com os `{#se}`.
    fn partes(&mut self, partes: &[Parte], saida: &mut Saida) -> Result<(), ParseError> {
        for p in partes {
            match p {
                Parte::Texto(t) => saida.texto(&t.replace('"', "&quot;")),
                Parte::Exp(e) => {
                    let e = self.reescreve(e.clone())?;
                    let loc = exp_loc(&e);
                    saida.exp(chama(loc, var(loc, "titan_html"), vec![como_texto(e)]));
                }
                Parte::Se { ramos, senao } => {
                    let mut thens = Vec::new();
                    for (cond, dentro) in ramos {
                        let cond = self.reescreve(cond.clone())?;
                        let loc = exp_loc(&cond);
                        let mut sub = Saida::nova(&saida.alvo);
                        self.partes(dentro, &mut sub)?;
                        thens.push(Then { loc, condition: cond, block: bloco(loc, sub.fecha()) });
                    }
                    let loc = thens[0].loc;
                    let elsestat = match senao {
                        Some(dentro) => {
                            let mut sub = Saida::nova(&saida.alvo);
                            self.partes(dentro, &mut sub)?;
                            Some(Box::new(bloco(loc, sub.fecha())))
                        }
                        None => None,
                    };
                    saida.stat(Stat::StatIf { loc, thens, elsestat });
                }
            }
        }
        Ok(())
    }

    fn componente(
        &mut self,
        loc: Loc,
        modulo: Option<&str>,
        nome: &str,
        atributos: &[Atributo],
        filhos: &[No],
        saida: &mut Saida,
    ) -> Result<(), ParseError> {
        let mut campos = Vec::new();
        let mut carregar: Option<&'static str> = None;
        for a in atributos {
            if a.nome == "carregar" {
                let gatilho = match &a.valor {
                    Valor::Partes(partes) => match partes.as_slice() {
                        [Parte::Texto(t)] => GATILHOS.iter().find(|g| **g == t.as_str()).copied(),
                        _ => None,
                    },
                    _ => None,
                };
                let Some(gatilho) = gatilho else {
                    return Err(erro(
                        a.loc,
                        "`carregar` diz quando a ilha monta no navegador: `carregar=\"imediato\"`, \
                         `\"visivel\"`, `\"ocioso\"` ou `\"interacao\"`, escrito assim, sem `{}`.",
                    ));
                };
                if !filhos.is_empty() {
                    return Err(erro(
                        loc,
                        format!("`<{nome}>` é uma ilha (`carregar`), e uma ilha não recebe filhos: passe o que ela mostra como props."),
                    ));
                }
                carregar = Some(gatilho);
                continue;
            }
            if a.nome.starts_with("on") {
                return Err(erro(
                    a.loc,
                    format!("`<{nome}>` não recebe eventos: os eventos ficam nos elementos HTML do template dele."),
                ));
            }
            let exp = match &a.valor {
                Valor::Nenhum => Exp::ExpBool { loc, value: true },
                Valor::Exp(e) => self.reescreve(e.clone())?,
                Valor::Partes(partes) => {
                    let mut exps = Vec::new();
                    for p in partes {
                        exps.push(match p {
                            Parte::Texto(t) => s(loc, t),
                            Parte::Exp(e) => como_texto(self.reescreve(e.clone())?),
                            Parte::Se { .. } => {
                                return Err(erro(
                                    a.loc,
                                    format!(
                                        "`{{#se}}` no valor da prop `{}`: calcule o valor numa função do \
                                         componente e passe `{}={{f()}}`.",
                                        a.nome, a.nome
                                    ),
                                ));
                            }
                        });
                    }
                    if exps.len() == 1 { exps.pop().expect("um") } else { Exp::ExpConcat { loc, exps } }
                }
            };
            // A posição do atributo, e não a da tag, deslocada como ela.
            let base = loc.line - loc.line % BASE_DE_LINHA;
            let do_atributo = Loc { line: base + a.loc.line % BASE_DE_LINHA, col: a.loc.col };
            campos.push(Field { loc: do_atributo, name: FieldName::Name(a.nome.clone()), exp });
        }
        let filhos_exp = if filhos.is_empty() {
            s(loc, "")
        } else {
            let alvo = self.novo_nome("partes");
            saida.stat(Stat::StatDecl {
                loc,
                decls: vec![Decl {
                    loc,
                    name: alvo.clone(),
                    r#type: Some(Type::TypeArray { loc, subtype: Box::new(Type::TypeString { loc }) }),
                    option: false,
                }],
                exps: vec![Exp::ExpInitList { loc, fields: Vec::new() }],
            });
            let mut dentro = Saida::nova(&alvo);
            self.nos(filhos, &mut dentro)?;
            for st in dentro.fecha() {
                saida.stat(st);
            }
            chama(loc, var(loc, "titan_junta"), vec![var(loc, &alvo)])
        };
        let funcao = Componente::nome_do_render(nome);
        let alvo = match modulo {
            None => var(loc, &funcao),
            Some(m) => Exp::ExpVar {
                loc,
                var: Box::new(Var::VarDot { loc, exp: Box::new(var(loc, m)), name: funcao }),
            },
        };
        let modulo_real = match modulo {
            None => self.modulo.to_string(),
            Some(m) => self.apelidos.get(m).cloned().unwrap_or_else(|| m.to_string()),
        };
        self.usos.push(UsoDeComponente {
            template: self.template.to_path_buf(),
            // A posição no `.html`, para o erro que a conferência dos usos
            // dá depois, fora do desaçúcar.
            loc: posicao_no_template(loc).map_or(loc, |(_, real)| real),
            modulo: modulo_real.clone(),
            nome: nome.to_string(),
            ilha: carregar.is_some(),
        });
        let Some(gatilho) = carregar else {
            saida.exp(chama(loc, alvo, vec![Exp::ExpInitList { loc, fields: campos }, filhos_exp]));
            return Ok(());
        };
        // A ilha (T140): o HTML do componente dentro de `<titan-ilha>`, que já
        // é uma raiz (os eventos de dentro são dela, e o morph de quem a
        // contém não mexe nela enquanto as props forem as mesmas), com as
        // props em JSON, e o runtime que a monta. O `<script>` repetido não
        // custa: o navegador carrega um módulo uma vez só.
        self.usa_ilha = true;
        let props = self.novo_nome("props");
        let tipo = match modulo {
            None => Type::TypeName { loc, name: nome.to_string() },
            Some(m) => Type::TypeQualName { loc, module: m.to_string(), name: nome.to_string() },
        };
        saida.stat(Stat::StatDecl {
            loc,
            decls: vec![Decl { loc, name: props.clone(), r#type: Some(tipo), option: false }],
            exps: vec![Exp::ExpInitList { loc, fields: campos }],
        });
        saida.texto(&format!(
            "<titan-ilha {RAIZ}=\"\" modulo=\"{modulo_real}.js\" componente=\"{nome}\" carregar=\"{gatilho}\" data-props=\""
        ));
        let json = Exp::ExpVar {
            loc,
            var: Box::new(Var::VarDot { loc, exp: Box::new(var(loc, JSON_DA_ILHA)), name: "codifica".to_string() }),
        };
        saida.exp(chama(loc, var(loc, "titan_html"), vec![chama(loc, json, vec![var(loc, &props)])]));
        saida.texto("\">");
        saida.exp(chama(loc, alvo, vec![var(loc, &props), s(loc, "")]));
        saida.texto("</titan-ilha><script type=\"module\" src=\"/_titan/titan/ilha.js\"></script>");
        Ok(())
    }
}

/// A mensagem do checker sobre uma expressão de template, nos termos do
/// template: sem o `..`, o `titan_render_*` e o `*Instancia` que o
/// desaçúcar introduziu.
pub fn traduz_mensagem(msg: &str) -> String {
    if let Some(tipo) = msg
        .strip_prefix("operando de `..` precisa ser string, integer, float, decimal, data ou data_hora, encontrado ")
        .and_then(|r| r.strip_suffix('.'))
    {
        return format!(
            "`{{...}}` mostra string, integer, float, decimal, data ou data_hora, e esta expressão é {tipo} (um boolean vai \
             num `{{#se}}`)."
        );
    }
    // As props de uma ilha (T140) vão em JSON pelo `json.codifica` que o
    // desaçúcar escreveu.
    if let Some(resto) = msg.strip_prefix("json.codifica não aceita ")
        && let Some((nome, motivo)) = resto.split_once(": ")
    {
        return format!("as props de `<{nome}>` vão ao navegador em JSON para montar a ilha, e {motivo}");
    }
    if let Some(resto) = msg.strip_prefix("função 'titan_render_")
        && let Some((snake, _)) = resto.split_once('\'')
    {
        let nome = camel(snake);
        return format!(
            "o componente `<{nome}>` não existe aqui: falta o `componente {nome}` (com `visao`) neste \
             módulo, ou o `import` do módulo dele e a tag qualificada (`<modulo.{nome}>`)."
        );
    }
    if msg.starts_with('\'')
        && let Some((alvo, resto)) = msg[1..].split_once('\'')
        && let Some((_, funcao)) = alvo.split_once("Instancia.")
        && let Some(n) = resto.strip_prefix(" espera ").and_then(|r| r.split_once(' ')).map(|(n, _)| n)
        && resto.ends_with("mas recebeu 0.")
    {
        return format!("o evento chama a função '{funcao}' sem argumentos, mas ela espera {n}.");
    }
    let mut saida = msg.to_string();
    while let Some(i) = saida.find("titan_render_") {
        let fim = saida[i + 13..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .map_or(saida.len(), |f| i + 13 + f);
        let nome = format!("<{}>", camel(&saida[i + 13..fim]));
        saida.replace_range(i..fim, &nome);
    }
    saida
}

/// `lista_produtos` → `ListaProdutos` (o inverso de `nome_do_render`).
fn camel(snake: &str) -> String {
    snake
        .split('_')
        .map(|p| {
            let mut cs = p.chars();
            cs.next().map(|c| c.to_ascii_uppercase().to_string() + cs.as_str()).unwrap_or_default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn componente() -> Componente {
        let loc = Loc { line: 1, col: 1 };
        Componente {
            loc,
            nome: "C".to_string(),
            instancia: "CInstancia".to_string(),
            props: vec![Decl { loc, name: "p".to_string(), r#type: Some(Type::TypeInteger { loc }), option: false }],
            estados: Vec::new(),
            funcoes: vec!["f".to_string(), "g".to_string(), "h".to_string(), "k".to_string()],
            assinaturas: [
                ("f".to_string(), Vec::new()),
                ("g".to_string(), vec![Decl { loc, name: "valor".to_string(), r#type: Some(Type::TypeString { loc }), option: false }]),
                ("h".to_string(), vec![Decl { loc, name: "marcada".to_string(), r#type: Some(Type::TypeBoolean { loc }), option: false }]),
                ("k".to_string(), vec![Decl { loc, name: "n".to_string(), r#type: Some(Type::TypeInteger { loc }), option: false }]),
            ]
            .into_iter()
            .collect(),
            visao: None,
            estilo: None,
            interativo: false,
        }
    }

    /// Lê e desaçucara um template, com as posições de volta no `.html`.
    fn gera(fonte: &str) -> Result<Vec<TopLevel>, ParseError> {
        gera_com_escopo(fonte, None)
    }

    fn gera_com_escopo(fonte: &str, escopo: Option<&str>) -> Result<Vec<TopLevel>, ParseError> {
        let c = componente();
        let nos = Leitor::novo(fonte, 0).documento()?;
        let apelidos = std::collections::HashMap::from([("ui".to_string(), "interface".to_string())]);
        Gerador {
            componente: &c,
            contador: 0,
            modulo: "app",
            apelidos: &apelidos,
            template: Path::new("c.html"),
            usos: Vec::new(),
            usa_ilha: false,
            interativo: false,
            escopo,
            na_cabeca: false,
            form: None,
            select: None,
            tipo_da_tag: None,
        }
        .gera(&nos)
        .map_err(|mut e| {
            if let Some((_, real)) = posicao_no_template(e.loc) {
                e.loc = real;
            }
            e
        })
    }

    #[test]
    fn t136_erros_do_template_com_posicao() {
        let casos: &[(&str, &str, (usize, usize))] = &[
            ("<p>{x</p>", "`{` sem o `}` que o fecha", (1, 4)),
            ("<p>{ }</p>", "`{}` vazio", (1, 4)),
            ("<div><p></div>", "`</div>` fecha o `<p>` da linha 1: esperava `</p>`", (1, 9)),
            ("<p>", "`<p>` sem o `</p>` que o fecha", (1, 1)),
            ("</p>", "`</p>` fecha um elemento que não foi aberto", (1, 1)),
            ("<br></br>", "`</br>` fecha um elemento que não foi aberto", (1, 5)),
            ("{:senao}", "`{:senao}` fora de um `{#se}`", (1, 1)),
            ("{/para}", "`{/para}` sem o `{#para}` que ele fecha", (1, 1)),
            ("{#se x}a", "este bloco não fecha: falta `{/se}`", (1, 1)),
            ("{#se x}a{/para}", "`{/para}` não fecha este bloco: esperava `{/se}`", (1, 9)),
            ("{#para x xs}{/para}", "esperava `em` depois da variável", (1, 10)),
            ("{#cada x}", "Esperava o fim da expressão", (1, 8)),
            ("{@pai}", "`{@pai` não existe", (1, 1)),
            ("<script>x</script>", "`<script>` no template não passa na CSP", (1, 1)),
            ("<style></style>", "use `estilo \"arquivo.css\"`", (1, 1)),
            ("<p style=\"x\"></p>", "o atributo `style` não passa na CSP", (1, 4)),
            ("<p a=1></p>", "vai entre aspas ou entre chaves", (1, 6)),
            ("<p a=\"1\" A=\"2\"></p>", "o atributo `A` aparece duas vezes", (1, 10)),
            ("<b onclick=\"alert(1)\"></b>", "JavaScript inline não passa na CSP", (1, 4)),
            ("<b onclick={z}></b>", "recebe o nome de uma função do componente 'C'", (1, 4)),
            ("a < b", "'<' solto no texto", (1, 3)),
            ("<!-- x", "comentário `<!--` sem o `-->`", (1, 1)),
            ("<a href=\"{#se x}a{/se}\"></a>", "`{#se}` no valor de `href`, que é um URL", (1, 4)),
            ("<p class=\"{#para x em y}\"></p>", "só cabem `{exp}` e `{#se}`", (1, 11)),
            ("<p class=\"{#se x}a\"></p>", "não fecha antes da aspa", (1, 19)),
            ("<Outro carregar=\"logo\" />", "`carregar` diz quando a ilha monta no navegador", (1, 8)),
            ("<Outro carregar={x} />", "escrito assim, sem `{}`", (1, 8)),
            ("<p>\n  <Outro carregar=\"visivel\">filho</Outro></p>", "`<Outro>` é uma ilha (`carregar`), e uma ilha não recebe filhos", (2, 3)),
            ("<Outro onclick={f} />", "não recebe eventos", (1, 8)),
            ("<Outro x=\"{#se c}a{/se}\" />", "`{#se}` no valor da prop `x`", (1, 8)),
            ("\n  {#para p em ps}{/para}", "'p' esconderia a prop 'p' do componente 'C'", (2, 10)),
            ("<p>{p\n + }</p>", "Esperava uma expressão", (2, 4)),
        ];
        for (fonte, esperado, (linha, coluna)) in casos {
            let erro = gera(fonte).expect_err(fonte);
            assert!(erro.message.contains(esperado), "{fonte}: {}", erro.message);
            assert_eq!((erro.loc.line, erro.loc.col), (*linha, *coluna), "{fonte}: {}", erro.message);
        }
    }

    /// T165: o evento passa o valor do campo ou a caixa marcada, pelo tipo
    /// do parâmetro da função; o resto é erro com a posição.
    #[test]
    fn t165_evento_com_o_valor_do_campo() {
        let gerado = format!(
            "{:?}",
            gera("<input oninput={g}><select onchange={g}></select><textarea oninput={g}></textarea>\
                  <input type=\"checkbox\" onchange={h}><input type=\"RADIO\" onchange={h}><button onclick={f}></button>")
                .expect("gera")
        );
        for trecho in [
            "data-t-input=\\\"g:valor\\\"",
            "data-t-change=\\\"g:valor\\\"",
            "data-t-change=\\\"h:marcada\\\"",
            "data-t-click=\\\"f\\\"",
        ] {
            assert!(gerado.contains(trecho), "faltou {trecho}: {gerado}");
        }
        let casos = [
            ("<button onclick={g}></button>", (1, 9), "`g` recebe o valor do campo (`string`), e `<button>` não tem valor"),
            ("<input onchange={h}>", (1, 8), "`h` recebe a caixa marcada (`boolean`)"),
            ("<input type={t} onchange={h}>", (1, 17), "com o `type` escrito"),
            ("<select onchange={h}></select>", (1, 9), "`h` recebe a caixa marcada"),
            ("<input oninput={k}>", (1, 8), "a função `k` de um evento recebe nada, o valor do campo"),
        ];
        for (fonte, (linha, coluna), trecho) in casos {
            let e = gera(fonte).expect_err(fonte);
            assert_eq!((e.loc.line, e.loc.col), (linha, coluna), "{fonte}: {}", e.message);
            assert!(e.message.contains(trecho), "{fonte}: {}", e.message);
        }
    }

    #[test]
    fn t163_erros_do_form_acao_com_posicao() {
        let casos = [
            ("<form acao=\"/x\"></form>", (1, 7), "`acao` recebe a rota do envio, pelo nome"),
            ("<form acao={outra(\"x\")}></form>", (1, 7), "`acao` recebe a rota do envio, pelo nome"),
            ("<form acao={rota(\"a\")} action=\"/b\"></form>", (1, 24), "`action` num `<form acao>`"),
            ("<form acao={rota(\"a\")}>\n  <form></form></form>", (2, 3), "`<form>` dentro de um `<form acao>`"),
            ("<p>{@erro}</p>", (1, 4), "`{@erro campo}` leva o nome de um campo"),
            ("<p>{@erro x}</p>", (1, 4), "`{@erro campo}` só vale dentro de um `<form acao={rota(...)}>`"),
        ];
        for (fonte, (linha, coluna), trecho) in casos {
            let e = gera(fonte).expect_err(fonte);
            assert_eq!((e.loc.line, e.loc.col), (linha, coluna), "{fonte}: {}", e.message);
            assert!(e.message.contains(trecho), "{fonte}: {}", e.message);
        }
        // Um formulário bem escrito vira as chamadas internas, com os campos
        // que ele leva.
        let gerado = format!("{:?}", gera("<form acao={rota(\"a\")}><input name=\"x\"><input name={n}></form>").expect("gera"));
        assert!(gerado.contains("titan_formulario") && gerado.contains("\"abre\"") && gerado.contains("\"campo\""));
    }

    #[test]
    fn t136_template_vira_metodo_e_funcao_de_render() {
        let gerados = gera("<!doctype html>\n<p class=\"a {#se p > 1}b{/se}\">{#p}{p}</p>{#para x em {1, 2}}<i>{x}</i>{:vazio}-{/para}{@filhos}")
            .unwrap_or_else(|e| panic!("esperava sucesso: {}", e.message));
        let nomes: Vec<String> = gerados
            .iter()
            .map(|t| match t {
                TopLevel::TopLevelMethod { class, name, .. } => format!("{class}:{name}"),
                TopLevel::TopLevelFunc { name, .. } => name.clone(),
                outro => panic!("{outro:?}"),
            })
            .collect();
        assert_eq!(nomes, ["CInstancia:titan_visao", "titan_render_c"]);
        let texto = format!("{:?}", gerados[0]);
        // O texto fixo seguido sai num push só, e `p` virou `self.p`.
        assert!(texto.contains("value: \"<!doctype html>\\n<p class=\\\"a \""), "{texto}");
        assert!(texto.contains("name: \"self\""), "{texto}");
        assert!(texto.contains("titan_lista_1"), "{texto}");
        assert_eq!(Componente::nome_do_render("ListaProdutos"), "titan_render_lista_produtos");
    }

    #[test]
    fn t141_todo_elemento_ganha_a_classe_de_escopo_menos_o_head() {
        let gerados = gera_com_escopo(
            "<html><head><meta charset=\"utf-8\"><title>t</title></head><body><p>a</p><b class>b</b>\
             <i class=\"x {#se p > 1}y{/se}\">c</i><u class={p}>d</u><Outro /></body></html>",
            Some("t-x"),
        )
        .unwrap_or_else(|e| panic!("esperava sucesso: {}", e.message));
        let texto = format!("{:?}", gerados[0]);
        for trecho in [
            "<html class=\\\"t-x\\\"><head><meta charset=\\\"utf-8\\\"><title>t</title></head><body class=\\\"t-x\\\">\
             <p class=\\\"t-x\\\">a</p><b class=\\\"t-x\\\">b</b><i class=\\\"x \"",
            // Depois do `{#se}` e da expressão, a classe no fim do valor.
            "value: \" t-x\\\">c</i><u class=\\\"\"",
            "value: \" t-x\\\">d</u>\"",
        ] {
            assert!(texto.contains(trecho), "faltou {trecho}:\n{texto}");
        }
        // O componente de dentro desenha a si mesmo, com a classe dele.
        assert!(!texto.contains("<Outro"), "{texto}");
        // Sem `estilo`, nenhuma classe.
        let sem = format!("{:?}", gera("<p>a</p>").expect("gera")[0]);
        assert!(sem.contains("value: \"<p>a</p>\""), "{sem}");
    }

    /// T198: no ARIA, a ausência não é o mesmo que `false`: o atributo sai
    /// sempre, escrito por extenso.
    #[test]
    fn t198_aria_de_verdadeiro_ou_falso() {
        let texto = format!("{:?}", gera("<b aria-pressed={p > 1} hidden={p > 2}>x</b>").expect("gera")[0]);
        for trecho in [" aria-pressed=\\\"true\\\"", " aria-pressed=\\\"false\\\"", "value: \" hidden\""] {
            assert!(texto.contains(trecho), "faltou {trecho}:\n{texto}");
        }
        // Os outros ARIA (um nome, um id) são texto.
        let texto = format!("{:?}", gera("<b aria-label={p}>x</b>").expect("gera")[0]);
        assert!(texto.contains("titan_html"), "{texto}");
    }

    #[test]
    fn t136_mensagens_do_checker_nos_termos_do_template() {
        assert_eq!(
            traduz_mensagem("operando de `..` precisa ser string, integer, float, decimal, data ou data_hora, encontrado boolean."),
            "`{...}` mostra string, integer, float, decimal, data ou data_hora, e esta expressão é boolean (um boolean vai num `{#se}`)."
        );
        assert!(traduz_mensagem("função 'titan_render_lista_produtos' não foi declarada.").contains("`<ListaProdutos>`"));
        assert_eq!(
            traduz_mensagem("'CInstancia.soma' espera 2 argumento(s), mas recebeu 0."),
            "o evento chama a função 'soma' sem argumentos, mas ela espera 2."
        );
        assert_eq!(traduz_mensagem("o módulo 'ui' não tem 'titan_render_botao'."), "o módulo 'ui' não tem '<Botao>'.");
        assert_eq!(
            traduz_mensagem("json.codifica não aceita Bruto: o campo 'r' de 'Bruto': o tipo opaco 'web.Requisicao' não tem forma JSON."),
            "as props de `<Bruto>` vão ao navegador em JSON para montar a ilha, e o campo 'r' de 'Bruto': o tipo opaco 'web.Requisicao' não tem forma JSON."
        );
    }
}
