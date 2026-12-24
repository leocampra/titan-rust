//! O que o autor está escrevendo no cursor (Titan Web, T192), lido do texto.
//!
//! Quem completa um nome quase sempre está num arquivo que ainda não se lê
//! (`produto.`, `rota("`), e a árvore dele não existe. O texto antes do cursor
//! diz o bastante: o caminho até o ponto, o nome entre aspas de um `rota(`, a
//! tag aberta de um template. Os tipos vêm da análise do programa.

/// Um passo do caminho até o ponto: `produto`, `busca(...)`, `[...]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Passo {
    Nome(String),
    Chamada(String),
    Indice,
}

/// De quem é um nome escrito entre aspas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aspas {
    /// `rota("...")`.
    Rota,
    /// `t("...")`.
    Traducao,
    /// `tarefa("...")`.
    Tarefa,
    /// `visao "..."` e `estilo "..."`.
    Arquivo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Contexto {
    /// Depois do ponto.
    Membro(Vec<Passo>),
    /// Um nome solto. `consulta` é o caminho até o passo (`onde`...) em que o
    /// cursor está, e o passo.
    Nome { consulta: Option<(Vec<Passo>, String)> },
    /// Depois de `:`, numa declaração.
    Tipo,
    Aspas(Aspas),
    /// Depois de `{#`, `{:`, `{/` ou `{@`.
    Bloco(char),
    /// O nome de uma tag: o módulo, se já há um ponto.
    Tag(Option<String>),
    /// Dentro da tag de um componente, com os atributos já escritos.
    Atributo { tag: String, escritos: Vec<String> },
    /// O campo de um formulário: `{@erro x}` e `name="x"`, com a rota do
    /// `<form acao>` em que está.
    CampoDoForm(String),
    /// Texto, comentário ou uma string qualquer.
    Nada,
}

/// O que o cursor está escrevendo, e onde o nome dele começa (em caracteres,
/// desde o começo do texto).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    pub contexto: Contexto,
    pub nome: usize,
    /// Onde a expressão começa (o `p` de `p.nome`).
    pub expressao: usize,
    /// Num template, o `{` ou o `<` que ainda não fechou.
    pub abertura: Option<usize>,
}

pub fn e_de_nome(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn volta_espacos(texto: &[char], mut i: usize) -> usize {
    while i > 0 && texto[i - 1].is_whitespace() {
        i -= 1;
    }
    i
}

fn volta_nome(texto: &[char], mut i: usize) -> usize {
    while i > 0 && e_de_nome(texto[i - 1]) {
        i -= 1;
    }
    i
}

/// O índice do que abre o `)` ou o `]` em `texto[fim - 1]`.
fn volta_par(texto: &[char], fim: usize) -> Option<usize> {
    let mut fundo = 0;
    let mut i = fim;
    let mut em_texto = false;
    while i > 0 {
        i -= 1;
        match texto[i] {
            '"' => em_texto = !em_texto,
            _ if em_texto => {}
            ')' | ']' | '}' => fundo += 1,
            '(' | '[' | '{' => {
                fundo -= 1;
                if fundo == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// O caminho que termina em `texto[..fim]` (o que está antes do ponto), e onde
/// ele começa. `None` se o que há ali não é um caminho.
pub fn caminho(texto: &[char], fim: usize) -> Option<(Vec<Passo>, usize)> {
    let mut passos = Vec::new();
    let mut i = volta_espacos(texto, fim);
    loop {
        let mut chamada = false;
        loop {
            match i.checked_sub(1).map(|a| texto[a]) {
                Some(')') if !chamada => {
                    i = volta_par(texto, i)?;
                    chamada = true;
                }
                Some(']') if !chamada => {
                    i = volta_par(texto, i)?;
                    passos.push(Passo::Indice);
                }
                _ => break,
            }
        }
        let inicio = volta_nome(texto, i);
        if inicio == i || texto[inicio].is_ascii_digit() {
            return None;
        }
        let nome: String = texto[inicio..i].iter().collect();
        passos.push(if chamada { Passo::Chamada(nome) } else { Passo::Nome(nome) });
        let antes = volta_espacos(texto, inicio);
        // `p:total()` é uma chamada de método; o `:` de uma declaração não
        // vem antes de uma chamada.
        let liga = antes > 0 && (texto[antes - 1] == '.' || (texto[antes - 1] == ':' && chamada));
        if !liga || (antes > 1 && texto[antes - 2] == '.') {
            passos.reverse();
            return Some((passos, inicio));
        }
        i = volta_espacos(texto, antes - 1);
    }
}

/// O `(` aberto em que o cursor está, e o nome antes dele.
fn chamada_aberta(texto: &[char], fim: usize, limite: usize) -> Option<(usize, String)> {
    let mut fundo = 0;
    let mut i = fim;
    let mut em_texto = false;
    while i > limite {
        i -= 1;
        match texto[i] {
            '"' => em_texto = !em_texto,
            _ if em_texto => {}
            ')' | ']' | '}' => fundo += 1,
            '(' if fundo == 0 => {
                let f = volta_espacos(texto, i);
                let inicio = volta_nome(texto, f);
                return (inicio < f).then(|| (inicio, texto[inicio..f].iter().collect()));
            }
            '(' | '[' | '{' => fundo -= 1,
            _ => {}
        }
    }
    None
}

/// Os passos de consulta em que um nome solto é uma coluna.
const COM_COLUNAS: &[&str] =
    &["onde", "ordenar", "ordenar_desc", "agrupar", "com", "soma", "media", "minimo", "maximo", "selecionar", "atualizar"];

/// Uma expressão da linguagem que termina no cursor. `limite` é onde ela pode
/// começar: o `{` num template, ou o começo do arquivo.
fn expressao(texto: &[char], cursor: usize, limite: usize) -> (Contexto, usize, usize) {
    let nome = volta_nome(texto, cursor);
    let ponto = volta_espacos(texto, nome);
    if ponto > limite && texto[ponto - 1] == '.' && (ponto < 2 || texto[ponto - 2] != '.') {
        return match caminho(texto, ponto - 1) {
            Some((passos, inicio)) => (Contexto::Membro(passos), nome, inicio),
            None => (Contexto::Nada, nome, nome),
        };
    }
    let consulta = chamada_aberta(texto, nome, limite).and_then(|(inicio, passo)| {
        if !COM_COLUNAS.contains(&passo.as_str()) {
            return None;
        }
        let ponto = volta_espacos(texto, inicio);
        (ponto > limite && texto[ponto - 1] == '.').then_some(())?;
        Some((caminho(texto, ponto - 1)?.0, passo))
    });
    (Contexto::Nome { consulta }, nome, nome)
}

/// De quem é a string que abre em `texto[aspas]`.
fn dono_das_aspas(texto: &[char], aspas: usize) -> Option<Aspas> {
    let fim = volta_espacos(texto, aspas);
    if fim > 0 && texto[fim - 1] == '(' {
        let f = volta_espacos(texto, fim - 1);
        let inicio = volta_nome(texto, f);
        if inicio > 0 && matches!(texto[inicio - 1], '.' | ':') {
            return None;
        }
        return match texto[inicio..f].iter().collect::<String>().as_str() {
            "rota" => Some(Aspas::Rota),
            "t" => Some(Aspas::Traducao),
            "tarefa" => Some(Aspas::Tarefa),
            _ => None,
        };
    }
    let inicio = volta_nome(texto, fim);
    match texto[inicio..fim].iter().collect::<String>().as_str() {
        "visao" | "estilo" => Some(Aspas::Arquivo),
        _ => None,
    }
}

/// O contexto do cursor num `.titan`.
pub fn no_titan(texto: &[char], cursor: usize) -> Cursor {
    let linha = texto[..cursor].iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1);
    // Strings e comentários, desde o começo da linha.
    let mut i = linha;
    let mut aberta = None;
    while i < cursor {
        match (texto[i], aberta) {
            ('\\', Some(_)) => i += 1,
            ('"', Some(_)) => aberta = None,
            ('"', None) => aberta = Some(i),
            ('-', None) if texto.get(i + 1) == Some(&'-') => {
                return Cursor { contexto: Contexto::Nada, nome: cursor, expressao: cursor, abertura: None };
            }
            _ => {}
        }
        i += 1;
    }
    if let Some(aspas) = aberta {
        let contexto = dono_das_aspas(texto, aspas).map_or(Contexto::Nada, Contexto::Aspas);
        return Cursor { contexto, nome: aspas + 1, expressao: aspas, abertura: None };
    }
    let (mut contexto, nome, expressao) = expressao(texto, cursor, 0);
    // `x: `, `x: {` e `f(a: `: um tipo. O `a:b()` não tem espaço nem nome
    // antes de nada, e fica como está.
    if matches!(contexto, Contexto::Nome { .. }) {
        let mut antes = volta_espacos(texto, nome);
        while antes > linha && texto[antes - 1] == '{' {
            antes = volta_espacos(texto, antes - 1);
        }
        if antes > linha && texto[antes - 1] == ':' {
            contexto = Contexto::Tipo;
        }
    }
    Cursor { contexto, nome, expressao, abertura: None }
}

/// Onde o cursor está num template.
enum Estado {
    Texto,
    Comentario,
    /// Dentro de uma tag, desde o `<`; com o valor de um atributo aberto.
    Tag { inicio: usize, valor: Option<usize> },
}

/// O contexto do cursor num `.html`.
pub fn no_html(texto: &[char], cursor: usize) -> Cursor {
    let mut estado = Estado::Texto;
    // O `{` aberto, a profundidade das chaves dentro dele e a string aberta.
    let mut chave: Option<(usize, usize, Option<usize>)> = None;
    // A rota do último `<form acao>` ainda aberto.
    let mut form: Option<String> = None;
    let mut i = 0;
    let comeca = |i: usize, com: &str| {
        let alvo: Vec<char> = com.chars().collect();
        texto[i..cursor].starts_with(&alvo)
    };
    while i < cursor {
        let c = texto[i];
        if let Some((inicio, fundo, aspas)) = &mut chave {
            match (c, *aspas) {
                ('\\', Some(_)) => i += 1,
                ('"', Some(_)) => *aspas = None,
                ('"', None) => *aspas = Some(i),
                (_, Some(_)) => {}
                ('{', None) => *fundo += 1,
                ('}', None) if *fundo == 0 => {
                    let _ = inicio;
                    chave = None;
                }
                ('}', None) => *fundo -= 1,
                _ => {}
            }
            i += 1;
            continue;
        }
        match &mut estado {
            Estado::Comentario => {
                if comeca(i, "-->") {
                    estado = Estado::Texto;
                }
            }
            Estado::Texto => {
                if comeca(i, "<!--") {
                    estado = Estado::Comentario;
                } else if comeca(i, "</form") {
                    form = None;
                } else if c == '{' {
                    chave = Some((i, 0, None));
                } else if c == '<' && (i + 1 == cursor || texto[i + 1].is_alphabetic()) {
                    estado = Estado::Tag { inicio: i, valor: None };
                }
            }
            Estado::Tag { inicio, valor } => match (c, *valor) {
                ('{', _) => chave = Some((i, 0, None)),
                ('"', Some(_)) => *valor = None,
                ('"', None) => *valor = Some(i),
                ('>', None) => {
                    let tag: String = texto[*inicio..i].iter().collect();
                    if tag.starts_with("<form") {
                        form = rota_do_form(&tag);
                    }
                    estado = Estado::Texto;
                }
                _ => {}
            },
        }
        i += 1;
    }

    let nada = Cursor { contexto: Contexto::Nada, nome: cursor, expressao: cursor, abertura: None };
    if let Some((inicio, _, aspas)) = chave {
        if let Some(aspas) = aspas {
            let contexto = dono_das_aspas(texto, aspas).map_or(Contexto::Nada, Contexto::Aspas);
            return Cursor { contexto, nome: aspas + 1, expressao: aspas, abertura: Some(inicio) };
        }
        let dentro: String = texto[inicio + 1..cursor].iter().collect();
        if let Some(marca) = dentro.chars().next().filter(|c| "#:/@".contains(*c)) {
            let palavra = &dentro[1..];
            if palavra.chars().all(e_de_nome) {
                return Cursor { contexto: Contexto::Bloco(marca), nome: inicio + 2, expressao: inicio, abertura: Some(inicio) };
            }
            if palavra.starts_with("erro") {
                let nome = volta_nome(texto, cursor);
                let contexto = form.map_or(Contexto::Nada, Contexto::CampoDoForm);
                return Cursor { contexto, nome, expressao: nome, abertura: Some(inicio) };
            }
            // O nome da variável do `{#para}`, antes do `em`.
            if palavra.starts_with("para") && !palavra.contains(" em ") {
                return Cursor { abertura: Some(inicio), ..nada };
            }
        }
        let (contexto, nome, expressao) = expressao(texto, cursor, inicio + 1);
        return Cursor { contexto, nome, expressao, abertura: Some(inicio) };
    }
    let Estado::Tag { inicio, valor } = estado else {
        return nada;
    };
    let tag: String = texto[inicio + 1..cursor].iter().collect();
    if let Some(aspas) = valor {
        let fim = volta_espacos(texto, aspas);
        let atributo = fim.checked_sub(1).filter(|i| texto[*i] == '=').map(|igual| {
            let fim = volta_espacos(texto, igual);
            texto[volta_nome(texto, fim)..fim].iter().collect::<String>()
        });
        let contexto = match (atributo.as_deref(), form) {
            (Some("name"), Some(rota)) => Contexto::CampoDoForm(rota),
            _ => Contexto::Nada,
        };
        return Cursor { contexto, nome: aspas + 1, expressao: aspas, abertura: Some(inicio) };
    }
    let nome = volta_nome(texto, cursor);
    if tag.chars().all(|c| e_de_nome(c) || c == '.') {
        let modulo = tag.split_once('.').map(|(m, _)| m.to_string());
        return Cursor { contexto: Contexto::Tag(modulo), nome, expressao: inicio, abertura: Some(inicio) };
    }
    let nome_da_tag: String = tag.chars().take_while(|c| e_de_nome(*c) || *c == '.').collect();
    let componente = nome_da_tag.rsplit('.').next().is_some_and(|n| n.starts_with(char::is_uppercase));
    if componente && nome > 0 && texto[nome - 1].is_whitespace() {
        let escritos = atributos(&tag[nome_da_tag.len()..]);
        return Cursor {
            contexto: Contexto::Atributo { tag: nome_da_tag, escritos },
            nome,
            expressao: nome,
            abertura: Some(inicio),
        };
    }
    Cursor { abertura: Some(inicio), ..nada }
}

/// O nome da rota em `<form acao={rota("nome", ...)}`.
fn rota_do_form(tag: &str) -> Option<String> {
    let resto = tag.split_once("acao=")?.1.split_once("rota(\"")?.1;
    Some(resto.split('"').next()?.to_string())
}

/// Os nomes dos atributos já escritos.
fn atributos(tag: &str) -> Vec<String> {
    let chars: Vec<char> = tag.chars().collect();
    let mut nomes = Vec::new();
    let (mut fundo, mut em_texto) = (0, false);
    for (i, c) in chars.iter().enumerate() {
        match c {
            '"' => em_texto = !em_texto,
            '{' if !em_texto => fundo += 1,
            '}' if !em_texto => fundo -= 1,
            '=' if fundo == 0 && !em_texto => nomes.push(chars[volta_nome(&chars, i)..i].iter().collect()),
            _ => {}
        }
    }
    nomes
}

/// A string que contém o cursor, quando é o nome de alguém: de quem é, onde
/// começa e o texto.
pub fn nome_entre_aspas(texto: &[char], cursor: usize, html: bool) -> Option<(Aspas, usize, String)> {
    // No meio do nome, o contexto do cursor é o mesmo do fim dele.
    let c = if html { no_html(texto, cursor) } else { no_titan(texto, cursor) };
    let Contexto::Aspas(de) = c.contexto else {
        return None;
    };
    let fim = texto[c.nome..].iter().position(|c| *c == '"' || *c == '\n')? + c.nome;
    Some((de, c.nome, texto[c.nome..fim].iter().collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// O contexto no `|`.
    fn em(texto: &str, html: bool) -> Contexto {
        let chars: Vec<char> = texto.chars().filter(|c| *c != '|').collect();
        let cursor = texto.chars().position(|c| c == '|').expect("o cursor");
        if html { no_html(&chars, cursor).contexto } else { no_titan(&chars, cursor).contexto }
    }

    fn nome(n: &str) -> Passo {
        Passo::Nome(n.into())
    }

    fn chamada(n: &str) -> Passo {
        Passo::Chamada(n.into())
    }

    #[test]
    fn t192_o_contexto_num_titan() {
        let solto = Contexto::Nome { consulta: None };
        let casos: &[(&str, Contexto)] = &[
            ("local x = pro|", solto.clone()),
            ("if produto.no| then", Contexto::Membro(vec![nome("produto")])),
            ("return a.b[1].|", Contexto::Membro(vec![nome("a"), nome("b"), Passo::Indice])),
            ("return catalogo.busca(id, \")\").|", Contexto::Membro(vec![nome("catalogo"), chamada("busca")])),
            ("return p:total(1).|", Contexto::Membro(vec![nome("p"), chamada("total")])),
            (
                "return Produto\n    .onde(preco > 1)\n    .|",
                Contexto::Membro(vec![nome("Produto"), chamada("onde")]),
            ),
            (
                "return Produto.onde(ativo and pre|)",
                Contexto::Nome { consulta: Some((vec![nome("Produto")], "onde".into())) },
            ),
            ("return Produto.onde(p.|)", Contexto::Membro(vec![nome("p")])),
            ("return f(a, |", solto.clone()),
            ("return a .. |", solto.clone()),
            ("return 1.|", Contexto::Nada),
            ("function f(id: |", Contexto::Tipo),
            ("    itens: {Pro|", Contexto::Tipo),
            ("    itens: {catalogo.|", Contexto::Membro(vec![nome("catalogo")])),
            ("return rota(\"det|", Contexto::Aspas(Aspas::Rota)),
            ("return t(\"|\")", Contexto::Aspas(Aspas::Traducao)),
            ("tarefa(\"a|\")", Contexto::Aspas(Aspas::Tarefa)),
            ("    visao \"ca|\"", Contexto::Aspas(Aspas::Arquivo)),
            ("return x.rota(\"det|", Contexto::Nada),
            ("print(\"um p.|\")", Contexto::Nada),
            ("-- o p.|", Contexto::Nada),
        ];
        for (texto, esperado) in casos {
            assert_eq!(em(texto, false), *esperado, "{texto}");
        }
    }

    #[test]
    fn t192_o_contexto_num_template() {
        let solto = Contexto::Nome { consulta: None };
        let casos: &[(&str, Contexto)] = &[
            ("<p>um pro|</p>", Contexto::Nada),
            ("<p>{pro|", solto.clone()),
            ("<p title=\"x {produto.|}\">", Contexto::Membro(vec![nome("produto")])),
            ("{#se produto.|}", Contexto::Membro(vec![nome("produto")])),
            ("{#para p em lista.|}", Contexto::Membro(vec![nome("lista")])),
            ("{#para p|", Contexto::Nada),
            ("{#|", Contexto::Bloco('#')),
            ("{/pa|", Contexto::Bloco('/')),
            ("<a href={rota(\"|", Contexto::Aspas(Aspas::Rota)),
            ("<form class=\"a\" acao={rota(\"|\", id)}>", Contexto::Aspas(Aspas::Rota)),
            ("<form acao={rota(\"avalia\", id)}><input name=\"|", Contexto::CampoDoForm("avalia".into())),
            ("<form acao={rota(\"avalia\", id)}>{@erro no|}", Contexto::CampoDoForm("avalia".into())),
            ("<form acao={rota(\"avalia\", id)}></form>{@erro no|}", Contexto::Nada),
            ("<|\n<p>", Contexto::Tag(None)),
            ("<ui.Ca|", Contexto::Tag(Some("ui".into()))),
            (
                "<ui.Cartao produto={p} t=\"a b=c\" |",
                Contexto::Atributo { tag: "ui.Cartao".into(), escritos: vec!["produto".into(), "t".into()] },
            ),
            ("<div |", Contexto::Nada),
            ("<!-- {p.| -->", Contexto::Nada),
            ("a < b {x.|}", Contexto::Membro(vec![nome("x")])),
        ];
        for (texto, esperado) in casos {
            assert_eq!(em(texto, true), *esperado, "{texto}");
        }
    }

    #[test]
    fn t192_o_nome_entre_aspas_inteiro() {
        let texto: Vec<char> = "return rota(\"detalhe\", id)".chars().collect();
        assert_eq!(nome_entre_aspas(&texto, 16, false), Some((Aspas::Rota, 13, "detalhe".into())));
        assert_eq!(nome_entre_aspas(&texto, 8, false), None);
    }
}
