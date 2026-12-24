//! O pouco de HTML que um teste lê: o valor de um campo de formulário.

/// `teste.campo(r.corpo, "passe")`: o valor do campo `nome` da página, como
/// o navegador o enviaria: o de um `input` (os escondidos também), de um
/// `textarea` ou da opção escolhida de um `select`. Sem o campo, o teste
/// falha em `local`.
pub fn campo(local: &str, pagina: &str, nome: &str) -> String {
    match valor_do_campo(pagina, nome) {
        Some(v) => v,
        None => crate::confere::para(local, &format!("a página não tem um campo '{nome}'")),
    }
}

fn valor_do_campo(pagina: &str, nome: &str) -> Option<String> {
    let mut resto = pagina;
    while let Some(tag) = proxima_tag(resto) {
        resto = tag.depois;
        if tag.atributo("name").as_deref() != Some(nome) {
            continue;
        }
        match tag.nome {
            "input" => {
                // De um grupo de `radio`, o marcado.
                let tipo = tag.atributo("type").unwrap_or_default().to_ascii_lowercase();
                if tipo == "radio" && tag.atributo("checked").is_none() {
                    continue;
                }
                return Some(tag.atributo("value").unwrap_or_default());
            }
            "textarea" => {
                let texto = resto.split("</textarea").next().unwrap_or_default();
                // A primeira quebra de linha é do HTML, e não do valor.
                return Some(sem_entidades(texto.strip_prefix('\n').unwrap_or(texto)));
            }
            "select" => return Some(opcao_escolhida(resto.split("</select").next().unwrap_or_default())),
            _ => {}
        }
    }
    None
}

/// A opção com `selected`, ou a primeira.
fn opcao_escolhida(mut opcoes: &str) -> String {
    let mut primeira = None;
    while let Some(tag) = proxima_tag(opcoes) {
        opcoes = tag.depois;
        if tag.nome != "option" {
            continue;
        }
        let valor = tag.atributo("value").unwrap_or_else(|| {
            sem_entidades(opcoes.split('<').next().unwrap_or_default().trim())
        });
        if tag.atributo("selected").is_some() {
            return valor;
        }
        primeira.get_or_insert(valor);
    }
    primeira.unwrap_or_default()
}

struct Tag<'a> {
    nome: &'a str,
    atributos: &'a str,
    depois: &'a str,
}

/// A próxima tag de abertura; os comentários e as de fechamento passam.
fn proxima_tag(html: &str) -> Option<Tag<'_>> {
    let mut resto = html;
    loop {
        resto = &resto[resto.find('<')? + 1..];
        if let Some(comentario) = resto.strip_prefix("!--") {
            resto = &comentario[comentario.find("-->")? + 3..];
            continue;
        }
        if !resto.starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        let fim_do_nome = resto.find(|c: char| c.is_whitespace() || c == '>' || c == '/')?;
        // O `>` dentro de aspas não fecha a tag.
        let mut aspas = None;
        let fim = resto.char_indices().skip(fim_do_nome).find_map(|(i, c)| {
            match (aspas, c) {
                (None, '>') => return Some(i),
                (None, '"' | '\'') => aspas = Some(c),
                (Some(a), _) if a == c => aspas = None,
                _ => {}
            }
            None
        })?;
        return Some(Tag { nome: &resto[..fim_do_nome], atributos: &resto[fim_do_nome..fim], depois: &resto[fim + 1..] });
    }
}

impl Tag<'_> {
    /// O valor do atributo, já sem as entidades; o que não tem valor
    /// (`checked`) é o texto vazio.
    fn atributo(&self, nome: &str) -> Option<String> {
        let mut resto = self.atributos;
        loop {
            resto = resto.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
            if resto.is_empty() {
                return None;
            }
            let fim = resto.find(|c: char| c.is_whitespace() || c == '=' || c == '/').unwrap_or(resto.len());
            // Um `=` solto, sem nome: anda um, para não ficar no lugar.
            let (este, depois) = resto.split_at(fim.max(1));
            let mut valor = "";
            resto = depois.trim_start();
            if let Some(v) = resto.strip_prefix('=') {
                let v = v.trim_start();
                (valor, resto) = match v.chars().next().filter(|c| matches!(c, '"' | '\'')) {
                    Some(aspas) => v[1..].split_once(aspas).unwrap_or((&v[1..], "")),
                    None => v.split_at(v.find(char::is_whitespace).unwrap_or(v.len())),
                };
            }
            if este.eq_ignore_ascii_case(nome) {
                return Some(sem_entidades(valor));
            }
        }
    }
}

/// As entidades que o framework escreve; o `&amp;` por último, para não
/// desfazer duas vezes.
fn sem_entidades(texto: &str) -> String {
    [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#34;", "\""), ("&#39;", "'"), ("&#x27;", "'"), ("&amp;", "&")]
        .iter()
        .fold(texto.to_string(), |t, (de, para)| t.replace(de, para))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_valor_de_cada_tipo_de_campo() {
        let pagina = r#"<!-- <input name="a" value="comentário"> --><form action="/x>y">
            <input type=hidden name=a value=1><input value="A &amp; &quot;B&quot; > &amp;lt;" name='b' disabled/>
            <input type="radio" name="r" value="1"><input type="radio" name="r" value="2" checked>
            <textarea name="t" rows="3">
linha 1
&lt;2&gt;</textarea>
            <select name="s"><option value="x">X</option><option selected>Yes &amp; no</option></select>
            <select name="p"><option value="9">Nove</option></select><input name="vazio"></form>"#;
        let v = |n: &str| valor_do_campo(pagina, n);
        assert_eq!(v("a").as_deref(), Some("1"));
        assert_eq!(v("b").as_deref(), Some("A & \"B\" > &lt;"));
        assert_eq!(v("r").as_deref(), Some("2"));
        assert_eq!(v("t").as_deref(), Some("linha 1\n<2>"));
        assert_eq!(v("s").as_deref(), Some("Yes & no"));
        assert_eq!(v("p").as_deref(), Some("9"));
        assert_eq!(v("vazio").as_deref(), Some(""));
        assert_eq!(v("nao_tem"), None);
        assert_eq!(valor_do_campo("<input name=\"a", "a"), None);
        assert_eq!(valor_do_campo("<input = name=\"a\" value=\"1\">", "a").as_deref(), Some("1"));
    }
}
