//! As conferências: param o teste com uma mensagem que diz onde e o quê.

use serde_json::Value;

/// Quanto um valor ocupa numa linha antes de ir aberto, em várias.
const LARGURA: usize = 100;

/// `teste.igual(obtido, esperado)`: a igualdade é a dos valores (um decimal
/// 17.00 é igual a 17), em qualquer tipo com forma JSON. É ela que se mostra
/// quando os dois diferem.
pub fn igual<T: titan_json::serde::Serialize + PartialEq + ?Sized>(local: &str, obtido: &T, esperado: &T) {
    if obtido == esperado {
        return;
    }
    let (obtido, esperado) = (em_json(obtido), em_json(esperado));
    if obtido == esperado {
        // O que não vai ao JSON: um campo `privado`, ou um float que não é
        // número.
        para(
            local,
            &format!(
                "obtido e esperado: {}\nos dois só diferem no que não aparece aqui: um campo `privado` ou um \
                 float que não é número",
                mostra(&obtido)
            ),
        );
    }
    let mut detalhe = format!("obtido:   {}\nesperado: {}", mostra(&obtido), mostra(&esperado));
    // Num composto, os dois textos se parecem: diz onde está a diferença.
    if (obtido.is_array() || obtido.is_object())
        && let Some(d) = diferenca(&obtido, &esperado, String::new())
    {
        detalhe.push_str(&format!("\ndiferença: {d}"));
    }
    para(local, &detalhe);
}

/// `teste.confere(condicao)` e `teste.confere(condicao, mensagem)`.
pub fn confere(local: &str, condicao: bool, mensagem: &str) {
    if !condicao {
        para(local, if mensagem.is_empty() { "a condição não vale" } else { mensagem });
    }
}

/// `teste.contem(texto, parte)`: byte a byte, como o `texto.contem`.
pub fn contem(local: &str, texto: &str, parte: &str) {
    if !texto.contains(parte) {
        para(local, &format!("não achei:  {}\nno texto:   {}", aspas(parte), recorta(texto)));
    }
}

/// `teste.falha(mensagem)`: o teste chegou aonde não devia.
pub fn falha(local: &str, mensagem: &str) {
    para(local, mensagem);
}

/// Para o teste. `local` é `testes/gastos.titan:12`: a linha do fonte vai
/// junto, se o arquivo está ali (o `titan testar` roda na pasta do projeto).
pub(crate) fn para(local: &str, detalhe: &str) -> ! {
    let fonte = linha_do_fonte(local).map(|l| format!("\n    {l}")).unwrap_or_default();
    titan_runtime::abortar(&format!("{local}{fonte}\n{detalhe}"));
}

fn linha_do_fonte(local: &str) -> Option<String> {
    let (arquivo, linha) = local.rsplit_once(':')?;
    let n: usize = linha.parse().ok()?;
    let fonte = std::fs::read_to_string(arquivo).ok()?;
    fonte.lines().nth(n.checked_sub(1)?).map(|l| l.trim().to_string())
}

fn em_json<T: titan_json::serde::Serialize + ?Sized>(valor: &T) -> Value {
    match serde_json::to_value(valor) {
        Ok(v) => v,
        // O checker só deixa chegar aqui um tipo com forma JSON.
        Err(e) => titan_runtime::abortar(&format!("teste.igual: não deu para ler o valor: {e}")),
    }
}

/// O valor numa linha, ou aberto se não cabe.
fn mostra(v: &Value) -> String {
    let texto = v.to_string();
    if texto.chars().count() <= LARGURA {
        return texto;
    }
    serde_json::to_string_pretty(v).unwrap_or(texto)
}

/// O primeiro lugar em que os dois diferem, no jeito do Titan
/// (`itens[2].preco`, com índice a partir de 1).
fn diferenca(a: &Value, b: &Value, onde: String) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (chave, va) in x {
                let aqui = if onde.is_empty() { chave.clone() } else { format!("{onde}.{chave}") };
                match y.get(chave) {
                    None => return Some(format!("{aqui} só existe no obtido")),
                    Some(vb) => {
                        if let Some(d) = diferenca(va, vb, aqui) {
                            return Some(d);
                        }
                    }
                }
            }
            y.keys().find(|k| !x.contains_key(*k)).map(|k| {
                let aqui = if onde.is_empty() { k.clone() } else { format!("{onde}.{k}") };
                format!("{aqui} só existe no esperado")
            })
        }
        (Value::Array(x), Value::Array(y)) => {
            for (i, (va, vb)) in x.iter().zip(y).enumerate() {
                if let Some(d) = diferenca(va, vb, format!("{onde}[{}]", i + 1)) {
                    return Some(d);
                }
            }
            (x.len() != y.len()).then(|| {
                let lista = if onde.is_empty() { "a lista".to_string() } else { onde };
                format!("{lista} tem {} e devia ter {}", x.len(), y.len())
            })
        }
        _ if a == b => None,
        // O mesmo decimal com outras casas não é a diferença.
        (Value::String(x), Value::String(y)) if mesmo_decimal(x, y) => None,
        _ => Some(format!("{onde}: obtido {a}, esperado {b}")),
    }
}

fn mesmo_decimal(a: &str, b: &str) -> bool {
    match (titan_runtime::Decimal::de_texto(a), titan_runtime::Decimal::de_texto(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// O texto entre aspas, com as quebras de linha à vista.
fn aspas(texto: &str) -> String {
    Value::String(texto.to_string()).to_string()
}

/// O texto em que se procurou, que pode ser uma página inteira. Dela, o que
/// interessa é o que a pessoa vê: o começo é o `<main>` (ou o `<body>`), e não
/// o `<head>`, que só com o importmap já passa do máximo.
fn recorta(texto: &str) -> String {
    const MAXIMO: usize = 2000;
    if texto.chars().count() <= LARGURA {
        return aspas(texto);
    }
    let texto = ["<main", "<body"].iter().find_map(|t| texto.find(t)).map_or(texto, |i| &texto[i..]);
    let mut corte: String = texto.chars().take(MAXIMO).collect();
    if corte.len() < texto.len() {
        corte.push_str("\n[... o resto não coube aqui]");
    }
    format!("\n{corte}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn diz_onde_os_dois_diferem() {
        let d = |a: Value, b: Value| diferenca(&a, &b, String::new());
        assert_eq!(d(json!({"a": 1}), json!({"a": 1})), None);
        assert_eq!(
            d(json!({"itens": [{"preco": "1"}, {"preco": "2"}]}), json!({"itens": [{"preco": "1"}, {"preco": "3"}]})),
            Some("itens[2].preco: obtido \"2\", esperado \"3\"".to_string())
        );
        assert_eq!(d(json!([1, 2]), json!([1])), Some("a lista tem 2 e devia ter 1".to_string()));
        assert_eq!(d(json!({"x": {"y": [1]}}), json!({"x": {"y": []}})), Some("x.y tem 1 e devia ter 0".to_string()));
        assert_eq!(d(json!({"a": 1, "b": 2}), json!({"a": 1})), Some("b só existe no obtido".to_string()));
        assert_eq!(d(json!({"a": 1}), json!({"a": 1, "c": 2})), Some("c só existe no esperado".to_string()));
        assert_eq!(
            d(json!({"a": "17.00", "b": "2"}), json!({"a": "17", "b": "3"})),
            Some("b: obtido \"2\", esperado \"3\"".to_string())
        );
    }

    #[test]
    fn o_valor_grande_vai_aberto_e_a_pagina_e_recortada() {
        assert_eq!(mostra(&json!([1, 2])), "[1,2]");
        assert!(mostra(&json!(vec![1234567; 30])).contains("\n  1234567,\n"));
        assert_eq!(recorta("a\nb"), "\"a\\nb\"");
        let grande = recorta(&"ção ".repeat(1000));
        assert!(grande.ends_with("não coube aqui]") && grande.chars().count() < 2100);
        let pagina = format!("<html><head>{}</head><body><nav></nav><main>oi</main></body></html>", "x".repeat(3000));
        assert_eq!(recorta(&pagina), "\n<main>oi</main></body></html>");
    }
}
