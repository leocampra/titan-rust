//! O build do cliente para produção (Titan Web, T142).
//!
//! Dos arquivos do cliente (os módulos das telas e das ilhas, o runtime JS e
//! o CSS dos componentes), sai o `build/<nome>/cliente/dist/`:
//!
//! - cada JS minificado pelo oxc (compressão e troca de nomes locais; os
//!   exports e as propriedades ficam, porque o runtime os acha por nome);
//! - cada arquivo com o hash do conteúdo no nome (`titan/tela.3fa9c1d20b.js`),
//!   que o servidor entrega com cache imutável;
//! - o **importmap**, que leva cada import (`./titan/nucleo.js`) ao nome com
//!   hash. Os arquivos não mudam de texto: só o mapa sabe dos hashes. Num
//!   navegador sem importmap (ou que o ignore), os imports vão aos nomes
//!   simples, que o servidor entrega com ETag: mais lento, nunca quebrado;
//! - a **integridade** (`sha256-...`) de cada arquivo (T195), no atributo
//!   `integrity` do que a página pede e, no importmap, do que os módulos
//!   importam: o navegador não roda um arquivo que chegou trocado ou pela
//!   metade;
//! - o `'sha256-...'` do importmap, que é um script inline, para a CSP da
//!   página, sem `unsafe-inline`;
//! - por módulo de tela, os `<link rel="modulepreload">` do que ela importa
//!   e o `tela.js` com hash;
//! - o `manifesto.json`, com tudo isso por escrito.

use std::collections::{BTreeMap, BTreeSet};

use base64::Engine;
use sha2::{Digest, Sha256};

use crate::ast::Metodo;

/// Onde o servidor serve o cliente (o `PREFIXO_DO_CLIENTE` do `titan-web`).
const PREFIXO: &str = "/_titan/";

/// Um arquivo do `dist/`: o nome simples, o nome com hash e o conteúdo.
#[derive(Debug, Clone, PartialEq)]
pub struct ArquivoDist {
    pub nome: String,
    pub versao: String,
    pub conteudo: String,
}

impl ArquivoDist {
    /// O valor do atributo `integrity`.
    fn integridade(&self) -> String {
        sha256(self.conteudo.as_bytes())
    }

    /// `href="..." integrity="..."`, com o nome que tem o hash.
    fn atributos(&self, endereco: &str) -> String {
        format!("{endereco}=\"{PREFIXO}{}\" integrity=\"{}\"", self.versao, self.integridade())
    }
}

/// `sha256-<base64>`, como a CSP e o `integrity` o escrevem.
fn sha256(conteudo: &[u8]) -> String {
    format!("sha256-{}", base64::engine::general_purpose::STANDARD.encode(Sha256::digest(conteudo)))
}

/// Uma rota `como tela`, para o manifesto e as pré-cargas.
#[derive(Debug, Clone, PartialEq)]
pub struct Tela {
    pub metodo: Metodo,
    pub caminho: String,
    /// O arquivo do módulo do componente (`ui.js`).
    pub modulo: String,
    pub componente: String,
}

/// O cliente pronto para produção.
#[derive(Debug, Default)]
pub struct Dist {
    pub arquivos: Vec<ArquivoDist>,
    /// O `<link>` do CSS e o importmap, para o `<head>` de toda página.
    pub cabeca: String,
    /// `'sha256-...'` do importmap, para a CSP; vazio sem importmap.
    pub script_inline: String,
    /// Por módulo de tela: as pré-cargas e o `tela.js` com hash.
    pub telas: Vec<(String, String)>,
    /// O `<script>` do `formulario.js` (T164), para o `<head>` das páginas
    /// com `<form data-titan-form>`; vazio sem formulário de alteração.
    pub formulario: String,
    pub manifesto: String,
}

/// O JS minificado pelo oxc. O erro é de leitura do JS, que o próprio
/// compilador gerou: não deveria acontecer.
pub fn minifica_js(texto: &str) -> Result<String, String> {
    use oxc_allocator::Allocator;
    use oxc_codegen::{Codegen, CodegenOptions, CommentOptions};
    use oxc_mangler::MangleOptions;
    use oxc_minifier::{CompressOptions, Minifier, MinifierOptions};
    use oxc_parser::Source;
    use oxc_span::SourceType;

    let alocador = Allocator::default();
    let lido = Source::from_str(texto, SourceType::mjs(), &alocador).parse();
    if let Some(erro) = lido.diagnostics.first() {
        return Err(erro.to_string());
    }
    let mut programa = lido.program;
    let opcoes = MinifierOptions {
        mangle: Some(MangleOptions::default()),
        mangle_properties: None,
        compress: Some(CompressOptions::smallest()),
    };
    let minificado = Minifier::new(opcoes).minify(&alocador, &mut programa);
    Ok(Codegen::new()
        .with_options(CodegenOptions { minify: true, comments: CommentOptions::disabled(), ..CodegenOptions::default() })
        .with_scoping(minificado.scoping)
        .build(&programa)
        .code)
}

/// Os 10 primeiros dígitos hexadecimais do SHA-256: o hash do nome.
pub fn hash_curto(conteudo: &[u8]) -> String {
    Sha256::digest(conteudo).iter().take(5).map(|b| format!("{b:02x}")).collect()
}

/// `titan/tela.js` + hash → `titan/tela.<hash>.js`.
fn com_hash(nome: &str, hash: &str) -> String {
    match nome.rsplit_once('.') {
        Some((base, extensao)) if !base.ends_with('/') => format!("{base}.{hash}.{extensao}"),
        _ => format!("{nome}.{hash}"),
    }
}

/// Uma string em JSON (os nomes aqui são caminhos e identificadores).
fn texto_json(s: &str) -> String {
    let mut saida = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => saida.push_str("\\\""),
            '\\' => saida.push_str("\\\\"),
            c if (c as u32) < 0x20 => saida.push_str(&format!("\\u{:04x}", c as u32)),
            // Dentro de `<script>`: nunca um `<` cru.
            '<' => saida.push_str("\\u003c"),
            c => saida.push(c),
        }
    }
    saida.push('"');
    saida
}

/// Os módulos que um módulo importa estaticamente (`import ... from` e
/// `export ... from`), como caminhos do cliente (`titan/nucleo.js`). O texto
/// é o JS legível que o próprio compilador escreveu: um import por linha.
fn imports_de(nome: &str, texto: &str) -> Vec<String> {
    let dir = nome.rsplit_once('/').map_or("", |(d, _)| d);
    let mut saida = Vec::new();
    for linha in texto.lines() {
        let linha = linha.trim_start();
        if !(linha.starts_with("import ") || linha.starts_with("export ")) {
            continue;
        }
        let Some((_, resto)) = linha.split_once(" from \"") else { continue };
        let Some((alvo, _)) = resto.split_once('"') else { continue };
        let mut partes: Vec<&str> = if dir.is_empty() { Vec::new() } else { dir.split('/').collect() };
        let mut relativo = false;
        for p in alvo.split('/') {
            match p {
                "." => relativo = true,
                ".." => {
                    relativo = true;
                    partes.pop();
                }
                p => partes.push(p),
            }
        }
        if relativo {
            saida.push(partes.join("/"));
        }
    }
    saida
}

/// O fecho de imports estáticos a partir de `raiz`, sem a própria raiz.
fn fecho(raiz: &str, imports: &BTreeMap<&str, Vec<String>>) -> BTreeSet<String> {
    let mut vistos = BTreeSet::new();
    let mut pilha = vec![raiz.to_string()];
    while let Some(m) = pilha.pop() {
        for i in imports.get(m.as_str()).into_iter().flatten() {
            if i != raiz && vistos.insert(i.clone()) {
                pilha.push(i.clone());
            }
        }
    }
    vistos
}

/// Monta o `dist/` a partir dos arquivos do cliente (nome e texto legível)
/// e das telas do programa. Do runtime vai só o que os módulos do programa,
/// o `tela.js` e o `ilha.js` alcançam, e o `formulario.js` (T164) quando o
/// programa tem `<form acao>` de alteração.
pub fn monta(fontes: &[(String, String)], telas: &[Tela], formularios: bool) -> Result<Dist, String> {
    let mut dist = Dist::default();
    let imports: BTreeMap<&str, Vec<String>> =
        fontes.iter().map(|(nome, texto)| (nome.as_str(), imports_de(nome, texto))).collect();
    let mut alcancados: BTreeSet<String> = BTreeSet::new();
    for (nome, _) in fontes {
        if !nome.starts_with("titan/")
            || nome == "titan/tela.js"
            || nome == "titan/ilha.js"
            || (formularios && nome == "titan/formulario.js")
        {
            alcancados.insert(nome.clone());
            alcancados.extend(fecho(nome, &imports));
        }
    }
    for (nome, texto) in fontes.iter().filter(|(nome, _)| alcancados.contains(nome)) {
        let conteudo = if nome.ends_with(".js") {
            minifica_js(texto).map_err(|e| format!("não foi possível minificar '{nome}': {e}"))?
        } else {
            texto.clone()
        };
        let versao = com_hash(nome, &hash_curto(conteudo.as_bytes()));
        dist.arquivos.push(ArquivoDist { nome: nome.clone(), versao, conteudo });
    }
    dist.arquivos.sort_by(|a, b| a.nome.cmp(&b.nome));
    let arquivo = |nome: &str| dist.arquivos.iter().find(|a| a.nome == nome);

    // O CSS e o importmap, para toda página.
    if let Some(css) = arquivo("estilo.css") {
        dist.cabeca.push_str(&format!("<link rel=\"stylesheet\" {}>", css.atributos("href")));
    }
    let modulos: Vec<&ArquivoDist> = dist.arquivos.iter().filter(|a| a.nome.ends_with(".js")).collect();
    let importmap = (!modulos.is_empty()).then(|| {
        let par = |de: &str, para: &str| format!("{}:{}", texto_json(de), texto_json(para));
        let imports: Vec<String> = modulos
            .iter()
            .map(|a| par(&format!("{PREFIXO}{}", a.nome), &format!("{PREFIXO}{}", a.versao)))
            .collect();
        let mut integridade: Vec<String> =
            modulos.iter().map(|a| par(&format!("{PREFIXO}{}", a.versao), &a.integridade())).collect();
        // O `<script>` das ilhas vai no HTML do componente, com o nome
        // simples.
        if let Some(a) = arquivo("titan/ilha.js") {
            integridade.push(par(&format!("{PREFIXO}{}", a.nome), &a.integridade()));
        }
        format!("{{\"imports\":{{{}}},\"integrity\":{{{}}}}}", imports.join(","), integridade.join(","))
    });
    if let Some(mapa) = &importmap {
        dist.cabeca.push_str(&format!("<script type=\"importmap\">{mapa}</script>"));
        dist.script_inline = format!("'{}'", sha256(mapa.as_bytes()));
    }
    if formularios && let Some(formulario) = arquivo("titan/formulario.js") {
        dist.formulario = format!("<script type=\"module\" {}></script>", formulario.atributos("src"));
    }

    // Por módulo de tela: o que ele e o `tela.js` importam.
    let mut precargas: BTreeMap<String, Vec<&ArquivoDist>> = BTreeMap::new();
    for tela in telas {
        if precargas.contains_key(&tela.modulo) {
            continue;
        }
        let mut todos = fecho("titan/tela.js", &imports);
        todos.extend(fecho(&tela.modulo, &imports));
        todos.insert(tela.modulo.clone());
        todos.remove("titan/tela.js");
        precargas.insert(tela.modulo.clone(), todos.iter().filter_map(|m| arquivo(m)).collect());
    }
    let tela_js =
        arquivo("titan/tela.js").map_or_else(|| format!("src=\"{PREFIXO}titan/tela.js\""), |a| a.atributos("src"));
    for (modulo, arquivos) in &precargas {
        let mut html: String =
            arquivos.iter().map(|a| format!("<link rel=\"modulepreload\" {}>", a.atributos("href"))).collect();
        html.push_str(&format!("<script type=\"module\" {tela_js}></script>"));
        dist.telas.push((modulo.clone(), html));
    }

    // O manifesto.
    let mut m = String::from("{\n  \"arquivos\": {");
    let arquivos: Vec<String> =
        dist.arquivos.iter().map(|a| format!("\n    {}: {}", texto_json(&a.nome), texto_json(&a.versao))).collect();
    m.push_str(&arquivos.join(","));
    m.push_str(if arquivos.is_empty() { "},\n" } else { "\n  },\n" });
    m.push_str(&format!("  \"importmap\": {},\n", importmap.as_deref().unwrap_or("null")));
    m.push_str(&format!("  \"csp_script\": {},\n", texto_json(&dist.script_inline)));
    m.push_str("  \"telas\": {");
    let linhas: Vec<String> = telas
        .iter()
        .map(|t| {
            let urls: Vec<String> =
                precargas[&t.modulo].iter().map(|a| texto_json(&format!("{PREFIXO}{}", a.versao))).collect();
            format!(
                "\n    {}: {{\"modulo\": {}, \"componente\": {}, \"precarga\": [{}]}}",
                texto_json(&format!("{} {}", t.metodo.palavra().to_ascii_uppercase(), t.caminho)),
                texto_json(&t.modulo),
                texto_json(&t.componente),
                urls.join(", ")
            )
        })
        .collect();
    m.push_str(&linhas.join(","));
    m.push_str(if linhas.is_empty() { "}\n}\n" } else { "\n  }\n}\n" });
    dist.manifesto = m;
    Ok(dist)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(nome: &str, texto: &str) -> (String, String) {
        (nome.to_string(), texto.to_string())
    }

    #[test]
    fn t142_minifica_mantendo_exports_e_propriedades() {
        let js = "// comentário\nexport class Botao {\n  static titan_soma(self) {\n    const muito_longo = self.n;\n    self.n = muito_longo + 1;\n  }\n}\nexport function abrir(envelope) {\n  return envelope.modulo;\n}\n";
        let min = minifica_js(js).expect("minifica");
        assert!(min.len() < js.len() / 2, "{min}");
        for trecho in ["export", "Botao", "titan_soma", "abrir", ".modulo", ".n"] {
            assert!(min.contains(trecho), "faltou {trecho}: {min}");
        }
        assert!(!min.contains("comentário") && !min.contains("muito_longo"), "{min}");
        assert!(minifica_js("export const = ;").is_err());
    }

    #[test]
    fn t142_imports_relativos_ao_arquivo() {
        let texto = "import * as $ from \"./titan/nucleo.js\";\nimport * as $m_b from \"./b.js\";\nexport { x } from \"./c.js\";\nimport fs from \"node:fs\";\nconst s = 'import a from \"./nao.js\"';\n";
        assert_eq!(imports_de("a.js", texto), ["titan/nucleo.js", "b.js", "c.js"]);
        assert_eq!(imports_de("titan/tela.js", "import { a } from \"./componente.js\";\nimport b from \"../ui.js\";"), [
            "titan/componente.js",
            "ui.js"
        ]);
    }

    #[test]
    fn t142_dist_com_hash_importmap_csp_precarga_e_manifesto() {
        let fontes = vec![
            f("titan/tela.js", "import { abrir } from \"./componente.js\";\nexport const t = abrir;\n"),
            f("titan/componente.js", "import { le } from \"./props.js\";\nexport const abrir = le;\n"),
            f("titan/props.js", "export const le = 1;\n"),
            f("titan/nucleo.js", "export const n = 1;\n"),
            f("titan/json.js", "export const j = 1;\n"),
            f("ui.js", "import * as $ from \"./titan/nucleo.js\";\nexport class Inicio {}\n"),
            f("estilo.css", ".a.t-x{color:red}\n"),
        ];
        let telas = [
            Tela { metodo: Metodo::Get, caminho: "/".into(), modulo: "ui.js".into(), componente: "Inicio".into() },
            Tela { metodo: Metodo::Get, caminho: "/b".into(), modulo: "ui.js".into(), componente: "B".into() },
        ];
        let d = monta(&fontes, &telas, false).expect("monta");
        let v = |nome: &str| d.arquivos.iter().find(|a| a.nome == nome).expect(nome).versao.clone();
        // O hash é do conteúdo minificado, e muda com ele.
        assert!(v("titan/tela.js").starts_with("titan/tela.") && v("titan/tela.js").ends_with(".js"));
        assert_eq!(v("estilo.css").len(), "estilo..css".len() + 10);
        let outro = monta(&[f("ui.js", "export class Inicio { }\nexport const z = 2;\n")], &[], false).expect("monta");
        assert_ne!(outro.arquivos[0].versao, v("ui.js"));
        assert_eq!(d.arquivos.iter().find(|a| a.nome == "estilo.css").unwrap().conteudo, ".a.t-x{color:red}\n");

        // Do runtime, só o alcançado: o `json.js` não.
        assert!(d.arquivos.iter().all(|a| a.nome != "titan/json.js"));
        assert_eq!(d.arquivos.len(), 6);
        // A cabeça: o CSS e o importmap com todo JS (o CSS não).
        let soma = |nome: &str| {
            let conteudo = &d.arquivos.iter().find(|a| a.nome == nome).expect(nome).conteudo;
            format!("sha256-{}", base64::engine::general_purpose::STANDARD.encode(Sha256::digest(conteudo.as_bytes())))
        };
        let css = format!("<link rel=\"stylesheet\" href=\"/_titan/{}\" integrity=\"{}\">", v("estilo.css"), soma("estilo.css"));
        assert!(d.cabeca.starts_with(&format!("{css}<script type=\"importmap\">")), "{}", d.cabeca);
        let mapa = &d.cabeca[d.cabeca.find("{").unwrap()..d.cabeca.rfind("</script>").unwrap()];
        assert!(mapa.contains(&format!("\"/_titan/ui.js\":\"/_titan/{}\"", v("ui.js"))), "{mapa}");
        assert!(!mapa.contains("estilo"), "{mapa}");
        // T195: e a integridade de cada um, pelo nome que o import acha.
        let (_, integridade) = mapa.split_once("},\"integrity\":{").expect("a integridade");
        for m in ["ui.js", "titan/tela.js", "titan/props.js"] {
            assert!(integridade.contains(&format!("\"/_titan/{}\":\"{}\"", v(m), soma(m))), "{m}: {integridade}");
        }
        // A CSP libera exatamente esse bloco.
        let esperado = base64::engine::general_purpose::STANDARD.encode(Sha256::digest(mapa.as_bytes()));
        assert_eq!(d.script_inline, format!("'sha256-{esperado}'"));

        // A tela pré-carrega o módulo, o runtime da tela e o que importam (não o json.js).
        assert_eq!(d.telas.len(), 1);
        let (modulo, html) = &d.telas[0];
        assert_eq!(modulo, "ui.js");
        for m in ["titan/componente.js", "titan/props.js", "titan/nucleo.js", "ui.js"] {
            let link = format!("<link rel=\"modulepreload\" href=\"/_titan/{}\" integrity=\"{}\">", v(m), soma(m));
            assert!(html.contains(&link), "{m}: {html}");
        }
        assert!(!html.contains("json") && !html.contains(&format!("modulepreload\" href=\"/_titan/{}", v("titan/tela.js"))), "{html}");
        let tela = format!("src=\"/_titan/{}\" integrity=\"{}\"", v("titan/tela.js"), soma("titan/tela.js"));
        assert!(html.ends_with(&format!("<script type=\"module\" {tela}></script>")), "{html}");

        // O manifesto.
        for trecho in [
            format!("\"ui.js\": \"{}\"", v("ui.js")),
            format!("\"csp_script\": \"{}\"", d.script_inline),
            "\"GET /\": {\"modulo\": \"ui.js\", \"componente\": \"Inicio\", \"precarga\": [".to_string(),
            "\"GET /b\": {\"modulo\": \"ui.js\", \"componente\": \"B\"".to_string(),
        ] {
            assert!(d.manifesto.contains(&trecho), "faltou {trecho}:\n{}", d.manifesto);
        }
    }

    #[test]
    fn t195_a_integridade_do_formulario_e_da_ilha() {
        let fontes = vec![
            f("titan/ilha.js", "export const i = 1;\n"),
            f("titan/formulario.js", "export const f = 1;\n"),
        ];
        let d = monta(&fontes, &[], true).expect("monta");
        assert!(d.formulario.contains(" integrity=\"sha256-") && d.formulario.ends_with("></script>"), "{}", d.formulario);
        // A ilha é pedida pelo nome simples.
        assert!(d.cabeca.contains(",\"/_titan/titan/ilha.js\":\"sha256-"), "{}", d.cabeca);
    }

    #[test]
    fn t142_sem_cliente_o_dist_e_vazio() {
        let d = monta(&[], &[], false).expect("monta");
        assert!(d.arquivos.is_empty() && d.cabeca.is_empty() && d.script_inline.is_empty() && d.telas.is_empty());
        assert_eq!(d.manifesto, "{\n  \"arquivos\": {},\n  \"importmap\": null,\n  \"csp_script\": \"\",\n  \"telas\": {}\n}\n");
    }
}
