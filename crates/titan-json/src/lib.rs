//! Capability `json` (T117): `import json` num programa Titan.
//!
//! - `json.codifica(x)` → [`codifica`]: qualquer valor Titan com forma JSON
//!   (primitivas, `nil`, `T?`, arrays, maps com chave `string`/`integer`,
//!   records e enums) vira texto JSON. As chaves de objeto saem em ordem
//!   alfabética: um map do Titan é um `HashMap`, e sem ordenar o mesmo valor
//!   daria textos diferentes a cada execução.
//! - `json.decodifica(s) as T` → [`decodifica`]: o caminho de volta, falível.
//!   O erro diz **onde** (`itens[2].preco`, com índice a partir de 1, como os
//!   arrays do Titan) e **o quê**, em português.
//!
//! Os records e enums do programa ganham `Serialize`/`Deserialize` pelo
//! [`serde`] reexportado aqui, com `#[serde(crate = "titan_json::serde")]` —
//! o `Cargo.toml` gerado só precisa deste crate.

pub use serde;

use serde_path_to_error::Segment;
use titan_runtime::Erro;

/// `json.codifica(x)`.
pub fn codifica<T: serde::Serialize + ?Sized>(valor: &T) -> String {
    // Passar por `serde_json::Value` ordena as chaves: o `Map` do
    // `serde_json` é um `BTreeMap` sem a feature `preserve_order`.
    match serde_json::to_value(valor) {
        Ok(v) => v.to_string(),
        // O checker só deixa chegar aqui tipos com forma JSON; uma falha é
        // defeito do compilador, e sai como as outras falhas fatais do
        // runtime: mensagem em português, código 1, sem `panic`.
        Err(e) => titan_runtime::abortar(&format!(
            "json.codifica: não foi possível codificar o valor: {e}"
        )),
    }
}

/// `json.decodifica(s) as T`.
pub fn decodifica<T: serde::de::DeserializeOwned>(texto: &str) -> Result<T, Erro> {
    let mut leitor = serde_json::Deserializer::from_str(texto);
    let valor: T = serde_path_to_error::deserialize(&mut leitor).map_err(|e| {
        let caminho = caminho(e.path());
        traduz(e.inner(), caminho)
    })?;
    leitor.end().map_err(|e| traduz(&e, String::new()))?;
    Ok(valor)
}

/// O caminho do campo no jeito do Titan: `itens[2].preco`, índice a partir
/// de 1.
fn caminho(path: &serde_path_to_error::Path) -> String {
    let mut out = String::new();
    for segmento in path.iter() {
        match segmento {
            Segment::Seq { index } => out.push_str(&format!("[{}]", index + 1)),
            Segment::Map { key } => {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(key);
            }
            Segment::Enum { variant } => {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(variant);
            }
            Segment::Unknown => {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push('?');
            }
        }
    }
    out
}

fn traduz(erro: &serde_json::Error, mut caminho: String) -> Erro {
    use serde_json::error::Category;
    let bruto = erro.to_string();
    // O `Display` do serde_json acrescenta " at line L column C"; a posição
    // sai em português, separada.
    let mensagem = bruto
        .rsplit_once(" at line ")
        .map_or(bruto.as_str(), |(m, _)| m);
    let posicao = format!("linha {}, coluna {}", erro.line(), erro.column());
    match erro.classify() {
        Category::Syntax | Category::Eof => Erro::novo(format!(
            "json.decodifica: JSON malformado na {posicao}: {}.",
            traduz_sintaxe(mensagem, erro.classify() == Category::Eof)
        )),
        Category::Io => Erro::novo(format!("json.decodifica: erro de leitura: {mensagem}.")),
        Category::Data => {
            let detalhe = traduz_dado(mensagem, &mut caminho);
            if caminho.is_empty() {
                Erro::novo(format!("json.decodifica: {detalhe}."))
            } else {
                Erro::novo(format!("json.decodifica: no campo '{caminho}': {detalhe}."))
            }
        }
    }
}

fn traduz_sintaxe(m: &str, fim: bool) -> String {
    if fim {
        return "o texto acabou antes do fim do JSON".to_string();
    }
    match m {
        "expected value" => "esperava um valor".to_string(),
        "trailing characters" => "sobrou texto depois do JSON".to_string(),
        "expected `,` or `}`" => "esperava ',' ou '}'".to_string(),
        "expected `,` or `]`" => "esperava ',' ou ']'".to_string(),
        "expected `:`" => "esperava ':'".to_string(),
        "key must be a string" => "a chave de um objeto tem de ser texto entre aspas".to_string(),
        "invalid number" => "número inválido".to_string(),
        "number out of range" => "número fora da faixa".to_string(),
        "trailing comma" => "vírgula sobrando".to_string(),
        "control character (\\u0000-\\u001F) found while parsing a string" => {
            "caractere de controle dentro de um texto".to_string()
        }
        "invalid escape" => "escape inválido".to_string(),
        "expected ident" => "esperava true, false ou null".to_string(),
        outro => outro.to_string(),
    }
}

/// Traduz um erro de dado do serde (`invalid type`, `missing field`, ...).
/// `missing field` acrescenta o nome do campo ao caminho, que o serde aponta
/// para o objeto que o contém.
fn traduz_dado(m: &str, caminho: &mut String) -> String {
    if let Some(resto) = m.strip_prefix("missing field `") {
        let campo = resto.trim_end_matches('`');
        if !caminho.is_empty() {
            caminho.push('.');
        }
        caminho.push_str(campo);
        return "o campo é obrigatório e não veio".to_string();
    }
    if let Some(resto) = m.strip_prefix("duplicate field `") {
        return format!("o campo '{}' veio repetido", resto.trim_end_matches('`'));
    }
    for prefixo in ["invalid type: ", "invalid value: "] {
        if let Some(resto) = m.strip_prefix(prefixo)
            && let Some((veio, esperado)) = resto.split_once(", expected ")
        {
            return format!("esperava {}, veio {}", esperado_pt(esperado), veio_pt(veio));
        }
    }
    if let Some(resto) = m.strip_prefix("unknown variant `")
        && let Some((variante, depois)) = resto.split_once('`')
    {
        let opcoes: Vec<&str> = depois
            .split('`')
            .enumerate()
            .filter(|(i, _)| i % 2 == 1)
            .map(|(_, s)| s)
            .collect();
        return if opcoes.is_empty() {
            format!("variante desconhecida '{variante}'")
        } else {
            format!(
                "variante desconhecida '{variante}'; esperava uma destas: {}",
                opcoes.join(", ")
            )
        };
    }
    if let Some(resto) = m.strip_prefix("invalid length ")
        && let Some((n, esperado)) = resto.split_once(", expected ")
    {
        return format!("tamanho {n} inválido, esperava {}", esperado_pt(esperado));
    }
    m.to_string()
}

/// O que o serde diz que esperava, no vocabulário do Titan.
fn esperado_pt(e: &str) -> String {
    let e = e.trim();
    match e {
        "i64" | "i32" | "u64" | "an integer" => return "integer".to_string(),
        "f64" | "f32" | "a float" => return "float".to_string(),
        "a boolean" | "bool" => return "boolean".to_string(),
        "a string" | "a borrowed string" => return "string".to_string(),
        "a sequence" => return "um array".to_string(),
        "a map" => return "um objeto (map)".to_string(),
        "unit" => return "null (nil)".to_string(),
        _ => {}
    }
    if let Some(nome) = e.strip_prefix("struct ") {
        return format!("um objeto {nome}");
    }
    if let Some(nome) = e
        .strip_prefix("adjacently tagged enum ")
        .or_else(|| e.strip_prefix("enum "))
    {
        return format!("o enum {nome} (objeto com \"tipo\")");
    }
    if let Some(v) = e.strip_prefix("tuple variant ") {
        return format!("os dados da variante {}", v.replace("::", "."));
    }
    if let Some(n) = e.strip_prefix("a tuple of size ") {
        return format!("{n} valores");
    }
    e.to_string()
}

/// O que veio no JSON, no vocabulário do Titan.
fn veio_pt(v: &str) -> String {
    let v = v.trim();
    if let Some(x) = v.strip_prefix("integer ") {
        return format!("o integer {}", x.trim_matches('`'));
    }
    if let Some(x) = v.strip_prefix("floating point ") {
        return format!("o float {}", x.trim_matches('`'));
    }
    if let Some(x) = v.strip_prefix("boolean ") {
        return format!("o boolean {}", x.trim_matches('`'));
    }
    if let Some(x) = v.strip_prefix("string ") {
        return format!("a string {x}");
    }
    match v {
        "null" => "null".to_string(),
        "sequence" => "um array".to_string(),
        "map" => "um objeto".to_string(),
        "unit value" => "null".to_string(),
        outro => outro.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};
    use std::collections::HashMap;

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    struct Item {
        nome: String,
        preco: f64,
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    #[serde(tag = "tipo", content = "dados")]
    enum Forma {
        Ponto,
        Circulo(f64),
        Retangulo(f64, f64),
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    struct Pedido {
        id: i64,
        itens: Vec<Item>,
        obs: Option<String>,
        formas: Vec<Forma>,
        estoque: HashMap<String, i64>,
        por_id: HashMap<i64, bool>,
    }

    fn pedido() -> Pedido {
        Pedido {
            id: 7,
            itens: vec![
                Item {
                    nome: "caneta".into(),
                    preco: 2.5,
                },
                Item {
                    nome: "lápis".into(),
                    preco: 1.0,
                },
            ],
            obs: None,
            formas: vec![Forma::Ponto, Forma::Circulo(1.5), Forma::Retangulo(2.0, 3.0)],
            estoque: HashMap::from([("b".into(), 2), ("a".into(), 1)]),
            por_id: HashMap::from([(10, true), (2, false)]),
        }
    }

    #[test]
    fn decimal_vai_e_volta_como_string() {
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        struct Preco {
            valor: titan_runtime::Decimal,
        }
        let p = Preco {
            valor: titan_runtime::Decimal::de_texto("32.90").unwrap(),
        };
        assert_eq!(codifica(&p), r#"{"valor":"32.90"}"#);
        let volta: Preco = decodifica(r#"{"valor":"32.90"}"#).unwrap();
        assert_eq!(volta.valor.to_string(), "32.90");
        let erro = decodifica::<Preco>(r#"{"valor":32.9}"#).unwrap_err().to_string();
        assert_eq!(
            erro,
            "json.decodifica: no campo 'valor': esperava um decimal em texto (\"32.90\"), veio o float 32.9."
        );
        let erro = decodifica::<Preco>(r#"{"valor":"1e3"}"#).unwrap_err().to_string();
        assert_eq!(
            erro,
            "json.decodifica: no campo 'valor': esperava um decimal em texto (\"32.90\"), veio a string \"1e3\"."
        );
    }

    #[test]
    fn relacao_nao_carregada_fica_fora_do_json() {
        // Os atributos que o titanc põe no campo de relação e no `privado`
        // de um modelo (T148).
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        struct Categoria {
            id: i64,
            nome: String,
        }
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        struct Gasto {
            categoria_id: i64,
            #[serde(default, skip_serializing_if = "titan_runtime::Relacao::nao_esta_carregada")]
            categoria: titan_runtime::Relacao<Categoria>,
            #[serde(skip_serializing)]
            senha: String,
        }
        let mut g = Gasto {
            categoria_id: 2,
            categoria: titan_runtime::Relacao::nao_carregada(),
            senha: "x".to_string(),
        };
        assert_eq!(codifica(&g), r#"{"categoria_id":2}"#);
        g.categoria = titan_runtime::Relacao::carregada(Categoria { id: 2, nome: "Casa".to_string() });
        assert_eq!(codifica(&g), r#"{"categoria":{"id":2,"nome":"Casa"},"categoria_id":2}"#);
        let lido = decodifica::<Gasto>(r#"{"categoria_id":2,"senha":"y"}"#).unwrap();
        assert!(lido.categoria.nao_esta_carregada());
        let lido = decodifica::<Gasto>(r#"{"categoria_id":2,"categoria":null,"senha":"y"}"#).unwrap();
        assert!(lido.categoria.nao_esta_carregada());
        let lido =
            decodifica::<Gasto>(r#"{"categoria_id":2,"categoria":{"id":2,"nome":"Casa"},"senha":"y"}"#).unwrap();
        assert_eq!(lido.categoria.le("Gasto", "categoria").nome, "Casa");
    }

    #[test]
    fn datas_vao_e_voltam_como_string() {
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        struct Recibo {
            dia: titan_runtime::Data,
            criado_em: titan_runtime::DataHora,
        }
        let r = Recibo {
            dia: titan_runtime::Data::nova(2026, 12, 11).unwrap(),
            criado_em: titan_runtime::DataHora::de_ms(0).unwrap(),
        };
        let texto = r#"{"criado_em":"1970-01-01T00:00:00.000Z","dia":"2026-12-11"}"#;
        assert_eq!(codifica(&r), texto);
        assert_eq!(decodifica::<Recibo>(texto).unwrap(), r);
        let erro = decodifica::<Recibo>(r#"{"criado_em":"1970-01-01T00:00:00Z","dia":"11/12/2026"}"#)
            .unwrap_err()
            .to_string();
        assert_eq!(
            erro,
            "json.decodifica: no campo 'dia': esperava uma data em texto (\"2026-12-11\"), veio a string \"11/12/2026\"."
        );
        let erro = decodifica::<Recibo>(r#"{"criado_em":0,"dia":"2026-12-11"}"#).unwrap_err().to_string();
        assert_eq!(
            erro,
            "json.decodifica: no campo 'criado_em': esperava uma data e hora em texto (\"2026-12-11T13:45:00Z\"), veio o integer 0."
        );
    }

    #[test]
    fn ida_e_volta_de_todos_os_tipos() {
        let p = pedido();
        let texto = codifica(&p);
        let volta: Pedido = decodifica(&texto).expect("volta");
        assert_eq!(volta, p);
    }

    #[test]
    fn codifica_ordena_as_chaves_e_marca_o_enum() {
        let texto = codifica(&pedido());
        assert!(texto.contains(r#""estoque":{"a":1,"b":2}"#), "{texto}");
        assert!(texto.contains(r#"{"tipo":"Ponto"}"#), "{texto}");
        assert!(texto.contains(r#"{"dados":[2.0,3.0],"tipo":"Retangulo"}"#), "{texto}");
        assert!(texto.contains(r#""obs":null"#), "{texto}");
        // Sempre o mesmo texto para o mesmo valor.
        assert_eq!(texto, codifica(&pedido()));
    }

    #[test]
    fn opcional_ausente_vira_nil() {
        let p: Pedido = decodifica(
            r#"{"id":1,"itens":[],"formas":[],"estoque":{},"por_id":{}}"#,
        )
        .unwrap();
        assert_eq!(p.obs, None);
    }

    #[test]
    fn erro_de_tipo_aponta_o_caminho_com_indice_a_partir_de_1() {
        let e = decodifica::<Pedido>(
            r#"{"id":1,"itens":[{"nome":"a","preco":1},{"nome":"b","preco":"caro"}],"formas":[],"estoque":{},"por_id":{}}"#,
        )
        .unwrap_err();
        assert_eq!(
            e.mensagem,
            "json.decodifica: no campo 'itens[2].preco': esperava float, veio a string \"caro\"."
        );
    }

    #[test]
    fn campo_ausente_entra_no_caminho() {
        let e = decodifica::<Pedido>(
            r#"{"id":1,"itens":[{"nome":"a","preco":1},{"nome":"b"}],"formas":[],"estoque":{},"por_id":{}}"#,
        )
        .unwrap_err();
        assert_eq!(
            e.mensagem,
            "json.decodifica: no campo 'itens[2].preco': o campo é obrigatório e não veio."
        );
    }

    #[test]
    fn variante_desconhecida_lista_as_opcoes() {
        let e = decodifica::<Vec<Forma>>(r#"[{"tipo":"Ponto"},{"tipo":"Triangulo"}]"#).unwrap_err();
        assert!(
            e.mensagem.starts_with("json.decodifica: no campo '[2]")
                && e.mensagem.contains("variante desconhecida 'Triangulo'; esperava uma destas: Ponto, Circulo, Retangulo"),
            "{}",
            e.mensagem
        );
    }

    #[test]
    fn json_malformado_diz_linha_e_coluna() {
        let e = decodifica::<Vec<i64>>("[1, 2,").unwrap_err();
        assert_eq!(
            e.mensagem,
            "json.decodifica: JSON malformado na linha 1, coluna 6: o texto acabou antes do fim do JSON."
        );
        let e = decodifica::<i64>("1 2").unwrap_err();
        assert!(e.mensagem.contains("sobrou texto depois do JSON"), "{}", e.mensagem);
        let e = decodifica::<i64>("\"x\"").unwrap_err();
        assert_eq!(e.mensagem, "json.decodifica: esperava integer, veio a string \"x\".");
    }
}
