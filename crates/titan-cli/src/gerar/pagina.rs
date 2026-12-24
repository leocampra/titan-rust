//! `titan gerar controlador` e `titan gerar componente` (T190), e a moldura
//! que cerca as páginas geradas: a do projeto, se ele já tem uma, ou uma
//! nova.

use super::campos::{Campo, Tipo};
use super::nomes;
use super::obra::{Obra, Projeto};
use titanc::admin::titulo;

/// A moldura das páginas: um `componente Moldura` com a prop `titulo`.
pub struct Moldura {
    modulo: String,
    nova: bool,
}

impl Moldura {
    /// A do projeto (a do site antes da das contas), ou uma nova, no módulo
    /// `moldura`.
    pub fn do_projeto(projeto: &Projeto) -> Result<Moldura, String> {
        let achadas = &projeto.inventario.molduras;
        if let Some(modulo) = achadas.iter().find(|m| *m != "contas").or(achadas.first()) {
            return Ok(Moldura { modulo: modulo.clone(), nova: false });
        }
        if projeto.manifesto.modulo("moldura").is_some() || projeto.inventario.tipos.contains("Moldura") {
            return Err(
                "as páginas geradas usam um `componente Moldura` que só pede `titulo: string`, e o do projeto pede \
                 outra coisa: dê um `padrao` às outras props ou renomeie-o."
                    .to_string(),
            );
        }
        Ok(Moldura { modulo: "moldura".to_string(), nova: true })
    }

    /// `ui.Moldura`, como o template o escreve.
    pub fn tipo(&self) -> String {
        format!("{}.Moldura", self.modulo)
    }

    /// Acrescenta os arquivos dela à obra, se é nova.
    pub fn entra(&self, obra: &mut Obra) {
        if !self.nova {
            return;
        }
        obra.arquivos.push(("src/moldura.titan".to_string(), MOLDURA.to_string()));
        obra.arquivos.push(("src/moldura.html".to_string(), MOLDURA_HTML.to_string()));
        obra.arquivos.push(("src/moldura.css".to_string(), MOLDURA_CSS.to_string()));
        obra.modulos.push(("moldura".to_string(), "src/moldura.titan".to_string()));
    }
}

const MOLDURA: &str = "-- O que cerca as páginas do site: o <head>, o topo e o rodapé moram aqui.
componente Moldura
    prop titulo: string
    visao \"moldura.html\"
    estilo \"moldura.css\"
end
";

const MOLDURA_HTML: &str = "<!doctype html>
<html lang=\"pt-BR\">
<head>
<meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">
<title>{titulo}</title>
</head>
<body>
<header class=\"topo\"><a href=\"/\">Início</a></header>
<main>{@filhos}</main>
</body>
</html>
";

const MOLDURA_CSS: &str = "body { margin: 0; font-family: system-ui, sans-serif; line-height: 1.5; }
.topo { padding: 0.8rem 1rem; border-bottom: 1px solid #ddd; }
main { max-width: 60rem; margin: 0 auto; padding: 1rem; }
";

pub const CSS_DO_RECURSO: &str = ".recurso { max-width: 60rem; margin: 2rem auto; padding: 0 1rem; font-family: system-ui, sans-serif; }
.recurso table { width: 100%; border-collapse: collapse; }
.recurso th, .recurso td { padding: 0.5rem; text-align: left; border-bottom: 1px solid #ddd; }
.recurso dt { font-weight: 600; }
.recurso dd { margin: 0 0 0.8rem; }
.recurso .texto { white-space: pre-wrap; }
.recurso form { display: grid; gap: 0.4rem; max-width: 30rem; }
.recurso label { font-weight: 600; margin-top: 0.4rem; }
.recurso .caixa { font-weight: normal; display: flex; gap: 0.4rem; align-items: center; }
.recurso input, .recurso select, .recurso textarea { padding: 0.5rem; font: inherit; border: 1px solid #8a8a8a; border-radius: 0.3rem; }
.recurso [aria-invalid=\"true\"] { border-color: #b3261e; }
.recurso button, .recurso .botao { padding: 0.5rem 1rem; font: inherit; cursor: pointer; }
.recurso .perigo { color: #b3261e; }
.recurso .aviso { padding: 0.6rem; background: #eef6ee; border-radius: 0.3rem; }
.recurso .paginas { display: flex; gap: 1rem; margin: 1rem 0; }
";

/// `titan gerar controlador painel inicio mes`: uma página por ação.
pub fn controlador(projeto: &Projeto, modulo: &str, acoes: &[String]) -> Result<(), String> {
    nomes::confere_modulo(modulo)?;
    let mut acoes = acoes.to_vec();
    if acoes.is_empty() {
        acoes.push("inicio".to_string());
    }
    for (i, a) in acoes.iter().enumerate() {
        nomes::confere_nome(a)?;
        if acoes[..i].contains(a) {
            return Err(format!("a ação '{a}' aparece duas vezes."));
        }
    }
    let componente = |a: &str| format!("{}{}", nomes::camelo(modulo), nomes::camelo(a));
    // A primeira ação chamada `inicio` é a raiz do caminho.
    let caminho = |a: &str| if a == "inicio" { format!("/{modulo}") } else { format!("/{modulo}/{}", a.replace('_', "-")) };
    projeto.confere_tipos(&acoes.iter().map(|a| componente(a)).collect::<Vec<_>>())?;
    let moldura = Moldura::do_projeto(projeto)?;

    let mut fonte = format!(
        "-- {} (titan gerar controlador): uma função por página. O que ela recebe vem do\n-- caminho e da query, e o que \
         devolve são as props do componente.\nimport {}\n",
        titulo(modulo),
        moldura.modulo
    );
    let mut testes = format!("-- Os testes de /{modulo} (titan gerar controlador): `titan testar {modulo}`.\nimport teste\n");
    let mut rotas = format!("\n-- {} (titan gerar controlador).\nrotas web\n", titulo(modulo));
    let mut obra = Obra::default();
    for a in &acoes {
        let nome = componente(a);
        fonte.push_str(&format!(
            "\ncomponente {nome}\n    prop titulo: string\n    visao \"{modulo}_{a}.html\"\nend\n\nfunction {a}(): {nome}\n    \
             return {{titulo = \"{}\"}}\nend\n",
            titulo(if a == "inicio" { modulo } else { a })
        ));
        obra.arquivos.push((
            format!("src/{modulo}_{a}.html"),
            format!("<{m} titulo={{titulo}}>\n<h1>{{titulo}}</h1>\n<p>Esta página é src/{modulo}_{a}.html.</p>\n</{m}>\n", m = moldura.tipo()),
        ));
        rotas.push_str(&format!("    get \"{}\" -> {modulo}.{a}\n", caminho(a)));
        testes.push_str(&format!(
            "\nfunction teste_{a}()\n    local r = teste.navegador():abre(\"{}\")\n    teste.igual(r.status, 200)\nend\n",
            caminho(a)
        ));
    }
    rotas.push_str("end\n");
    obra.arquivos.insert(0, (format!("src/{modulo}.titan"), fonte));
    obra.arquivos.push((format!("testes/{modulo}.titan"), testes));
    obra.modulos.push((modulo.to_string(), format!("src/{modulo}.titan")));
    obra.imports.push(modulo.to_string());
    obra.rotas = rotas;
    moldura.entra(&mut obra);
    projeto.aplica(&obra)?;
    println!("criados: {}", obra.arquivos.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", "));
    println!("{}: as rotas", projeto.relativo(&projeto.manifesto.principal));
    for a in &acoes {
        println!("  GET {} -> {modulo}.{a}", caminho(a));
    }
    println!("\nPróximo passo: titan testar {modulo}, e titan servir para abrir as páginas.");
    Ok(())
}

/// `titan gerar componente Cartao titulo:string [--ilha]`.
pub fn componente(projeto: &Projeto, nome: &str, modulo: Option<&str>, props: &[Campo], ilha: bool) -> Result<(), String> {
    nomes::confere_tipo(nome)?;
    let modulo = modulo.map_or_else(|| titanc::checker::snake_case(nome), str::to_string);
    nomes::confere_modulo(&modulo)?;
    projeto.confere_tipos(&[nome.to_string()])?;
    let mut imports = Vec::new();
    for (i, p) in props.iter().enumerate() {
        if props[..i].iter().any(|o| o.nome == p.nome) {
            return Err(format!("a prop '{}' aparece duas vezes.", p.nome));
        }
        if ilha && ["aberto", "alterna"].contains(&p.nome.as_str()) {
            return Err(format!("'{}' é o nome do estado do exemplo da ilha: escolha outro para a prop.", p.nome));
        }
        if p.unico || p.indice {
            return Err(format!("`unico` e `indice` são da coluna de um modelo, e não da prop '{}'.", p.nome));
        }
        if let Tipo::Relacao { modulo: de, .. } = &p.tipo {
            if projeto.manifesto.modulo(de).is_none() {
                return Err(format!("o projeto não tem o módulo '{de}', da prop '{}'.", p.nome));
            }
            imports.push(format!("import {de}\n"));
        }
    }
    imports.sort();
    imports.dedup();
    let mut fonte = format!(
        "-- O componente {nome} (titan gerar componente){}.\n{}componente {nome}\n",
        if ilha { ": uma ilha, com o estado no navegador" } else { "" },
        if imports.is_empty() { String::new() } else { format!("{}\n", imports.concat()) }
    );
    let mut html = String::new();
    for p in props {
        fonte.push_str(&format!("    prop {}: {}\n", p.nome, p.no_modelo_da_prop()));
        match p.tipo {
            // O que um record mostra é de quem escreve o template.
            Tipo::Relacao { .. } => {}
            Tipo::Booleano => html.push_str(&format!("  {{#se {}}}<p>{}</p>{{/se}}\n", p.nome, titulo(&p.nome))),
            _ => html.push_str(&format!("  <p>{{{}}}</p>\n", p.nome)),
        }
    }
    let classe = modulo.replace('_', "-");
    if ilha {
        fonte.push_str("    estado aberto: boolean = false\n    function alterna()\n        aberto = not aberto\n    end\n");
        html = format!(
            "  <button type=\"button\" onclick={{alterna}}>{{#se aberto}}Fechar{{:senao}}Abrir{{/se}}</button>\n  {{#se \
             aberto}}\n{html}  <p>Aberto.</p>\n  {{/se}}\n"
        );
    } else {
        html.push_str("  {@filhos}\n");
    }
    fonte.push_str(&format!("    visao \"{modulo}.html\"\n    estilo \"{modulo}.css\"\nend\n"));
    let obra = Obra {
        arquivos: vec![
            (format!("src/{modulo}.titan"), fonte),
            (format!("src/{modulo}.html"), format!("<div class=\"{classe}\">\n{html}</div>\n")),
            (format!("src/{modulo}.css"), format!(".{classe} {{ padding: 1rem; }}\n")),
        ],
        modulos: vec![(modulo.clone(), format!("src/{modulo}.titan"))],
        ..Obra::default()
    };
    projeto.aplica(&obra)?;
    println!("criados: src/{modulo}.titan, src/{modulo}.html e src/{modulo}.css");
    println!("titan.toml: o módulo '{modulo}'");
    let atributos: String = props
        .iter()
        .map(|p| match p.tipo {
            Tipo::Texto { .. } => format!(" {}=\"...\"", p.nome),
            _ => format!(" {n}={{{n}}}", n = p.nome),
        })
        .collect();
    let uso = if ilha {
        format!("<{modulo}.{nome}{atributos} carregar=\"visivel\" />")
    } else {
        format!("<{modulo}.{nome}{atributos}>...</{modulo}.{nome}>")
    };
    println!("\nPara usar: `import {modulo}` no módulo da página e, no template dela:\n  {uso}");
    Ok(())
}
