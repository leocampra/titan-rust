//! A capability `formata` (T184): números, dinheiro e datas do jeito de cada
//! idioma.
//!
//! O primeiro argumento de cada função é o idioma da requisição, que o
//! código gerado põe (o programa escreve `formata.moeda(x, "BRL")`). A
//! tabela é a mesma do `formata.js`, e não o `Intl` do navegador: a página do
//! servidor e a do navegador têm de sair iguais, e o `Intl` muda de versão
//! para versão. Os testes a comparam com o `Intl` do Node.
//!
//! Os espaços entre o número e o símbolo são inseparáveis (U+00A0), para o
//! valor não quebrar de linha no meio.

use crate::formata_local;
use titan_runtime::{Data, DataHora, Decimal, decimal};

/// O espaço inseparável, e o estreito, que o francês usa nos milhares.
const NB: &str = "\u{a0}";
const NB_ESTREITO: &str = "\u{202f}";

/// Como um idioma escreve.
struct Jeito {
    milhar: &'static str,
    decimal: &'static str,
    /// Com quantos algarismos na parte inteira os milhares se separam: em
    /// espanhol, `1234` e `12.345`.
    separa_com: usize,
    data: &'static str,
    /// A hora de 1 a 12, com AM e PM.
    doze: bool,
    /// O símbolo do dinheiro antes do número.
    antes: bool,
    /// O símbolo que vem antes tem um espaço depois.
    espaco: bool,
    /// Os símbolos que mudam do padrão ([`simbolo`]).
    simbolos: &'static [(&'static str, &'static str)],
}

const PT_BR: Jeito = Jeito {
    milhar: ".",
    decimal: ",",
    separa_com: 4,
    data: "dd/mm/aaaa",
    doze: false,
    antes: true,
    espaco: true,
    simbolos: &[],
};

/// O jeito de `idioma`: a região, se ela muda alguma coisa, ou a língua. O
/// compilador já recusou o que não está aqui.
fn jeito(idioma: &str) -> Jeito {
    match idioma {
        "pt-PT" => Jeito { milhar: NB, separa_com: 5, antes: false, ..PT_BR },
        "en-GB" => Jeito { milhar: ",", decimal: ".", espaco: false, ..PT_BR },
        "es-MX" => Jeito { milhar: ",", decimal: ".", espaco: false, simbolos: &[("MXN", "$"), ("USD", "USD"), ("EUR", "EUR"), ("GBP", "GBP")], ..PT_BR },
        "es-AR" => Jeito { simbolos: &[("ARS", "$"), ("EUR", "EUR"), ("GBP", "GBP")], ..PT_BR },
        _ => match idioma.split('-').next().unwrap_or(idioma) {
            "en" => Jeito {
                milhar: ",",
                decimal: ".",
                data: "mm/dd/aaaa",
                doze: true,
                espaco: false,
                simbolos: &[("USD", "$")],
                ..PT_BR
            },
            "es" => Jeito { separa_com: 5, antes: false, simbolos: &[("GBP", "GBP")], ..PT_BR },
            "fr" => Jeito {
                milhar: NB_ESTREITO,
                antes: false,
                simbolos: &[("USD", "$US"), ("GBP", "£GB")],
                ..PT_BR
            },
            "de" => Jeito { data: "dd.mm.aaaa", antes: false, simbolos: &[("USD", "$")], ..PT_BR },
            "it" => Jeito { separa_com: 5, antes: false, simbolos: &[("USD", "USD")], ..PT_BR },
            _ => PT_BR,
        },
    }
}

/// O símbolo de uma moeda, ou o código dela.
fn simbolo<'a>(j: &Jeito, moeda: &'a str) -> &'a str {
    if let Some((_, s)) = j.simbolos.iter().find(|(m, _)| *m == moeda) {
        return s;
    }
    match moeda {
        "BRL" => "R$",
        "USD" => "US$",
        "EUR" => "€",
        "GBP" => "£",
        outra => outra,
    }
}

/// As casas de uma moeda: quase todas têm centavos.
fn casas_da_moeda(moeda: &str) -> i64 {
    match moeda {
        "CLP" | "JPY" | "KRW" | "PYG" | "VND" => 0,
        _ => 2,
    }
}

fn com_jeito(j: &Jeito, x: Decimal, casas: i64) -> String {
    let texto = decimal::formata(x, casas, j.decimal, "");
    let inteira = texto.trim_start_matches('-').chars().take_while(char::is_ascii_digit).count();
    if inteira < j.separa_com {
        return texto;
    }
    decimal::formata(x, casas, j.decimal, j.milhar)
}

/// `formata.numero(x, casas)`: `1.234,50`.
pub fn numero(idioma: &str, x: Decimal, casas: i64) -> String {
    com_jeito(&jeito(idioma), x, casas)
}

/// `formata.inteiro(n)`: `1.234`.
pub fn inteiro(idioma: &str, n: i64) -> String {
    com_jeito(&jeito(idioma), Decimal::de_inteiro(n), 0)
}

/// `formata.moeda(x, "BRL")`: `R$ 1.234,50`, com as casas da moeda.
pub fn moeda(idioma: &str, x: Decimal, moeda: &str) -> String {
    if moeda.len() != 3 || !moeda.bytes().all(|b| b.is_ascii_uppercase()) {
        titan_runtime::abortar(&format!(
            "formata.moeda: '{moeda}' não é o código de uma moeda; use o de três letras (\"BRL\", \"USD\", \"EUR\")."
        ));
    }
    let j = jeito(idioma);
    let texto = com_jeito(&j, x, casas_da_moeda(moeda));
    let (sinal, valor) = texto.strip_prefix('-').map_or(("", texto.as_str()), |v| ("-", v));
    let s = simbolo(&j, moeda);
    if !j.antes {
        return format!("{sinal}{valor}{NB}{s}");
    }
    // Um código no lugar do símbolo encostaria no número: `CHF1,234.50`.
    let espaco = if j.espaco || s == moeda { NB } else { "" };
    format!("{sinal}{s}{espaco}{valor}")
}

/// `formata.data(d)`: `22/12/2026`.
pub fn data(idioma: &str, d: Data) -> String {
    d.formata(jeito(idioma).data)
}

/// `formata.data_hora(t, fuso)`: `22/12/2026 15:04`, no fuso IANA dado; em
/// inglês, `12/22/2026, 3:04 PM`.
pub fn data_hora(idioma: &str, t: DataHora, fuso: &str) -> String {
    let j = jeito(idioma);
    if !j.doze {
        return formata_local(t, fuso, &format!("{} hh:mi", j.data));
    }
    let dia = formata_local(t, fuso, j.data);
    let hora: u32 = formata_local(t, fuso, "hh").parse().unwrap_or(0);
    let minuto = formata_local(t, fuso, "mi");
    let metade = if hora < 12 { "AM" } else { "PM" };
    let doze = if hora.is_multiple_of(12) { 12 } else { hora % 12 };
    format!("{dia}, {doze}:{minuto} {metade}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{data_de_texto, data_hora_de_texto};

    fn dec(t: &str) -> Decimal {
        Decimal::de_texto(t).unwrap()
    }

    #[test]
    fn numeros_e_dinheiro() {
        assert_eq!(numero("pt-BR", dec("1234.5"), 2), "1.234,50");
        assert_eq!(numero("en", dec("-1234567.891"), 1), "-1,234,567.9");
        assert_eq!(numero("es", dec("1234.5"), 2), "1234,50");
        assert_eq!(numero("es", dec("12345.5"), 0), "12.346");
        assert_eq!(numero("fr", dec("1234.5"), 2), "1\u{202f}234,50");
        assert_eq!(inteiro("de", -1234567), "-1.234.567");
        assert_eq!(moeda("pt-BR", dec("-1234.5"), "BRL"), "-R$\u{a0}1.234,50");
        assert_eq!(moeda("en-US", dec("1234.5"), "USD"), "$1,234.50");
        assert_eq!(moeda("en", dec("1234.5"), "CHF"), "CHF\u{a0}1,234.50");
        assert_eq!(moeda("de", dec("1234.5"), "EUR"), "1.234,50\u{a0}€");
        assert_eq!(moeda("pt-BR", dec("1234.6"), "JPY"), "JPY\u{a0}1.235");
        // O que arredonda para zero não fica com o sinal.
        assert_eq!(moeda("pt-BR", dec("-0.001"), "BRL"), "R$\u{a0}0,00");
    }

    #[test]
    fn datas_e_horas() {
        let d = data_de_texto("2026-02-03").unwrap();
        for (idioma, esperado) in [
            ("pt-BR", "03/02/2026"),
            ("en", "02/03/2026"),
            ("en-GB", "03/02/2026"),
            ("de", "03.02.2026"),
        ] {
            assert_eq!(data(idioma, d), esperado, "{idioma}");
        }
        let t = data_hora_de_texto("2026-02-03T15:04:00Z").unwrap();
        assert_eq!(data_hora("pt-BR", t, "America/Sao_Paulo"), "03/02/2026 12:04");
        assert_eq!(data_hora("en", t, "America/Sao_Paulo"), "02/03/2026, 12:04 PM");
        assert_eq!(data_hora("en", t, "UTC"), "02/03/2026, 3:04 PM");
        assert_eq!(data_hora("en", t, "Asia/Tokyo"), "02/04/2026, 12:04 AM");
    }
}
