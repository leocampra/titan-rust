//! O que muda de um banco para outro nas consultas: as partes de uma data
//! e o padrão do `contem`. Nomes, parâmetros e tipos de coluna estão na
//! `titan-esquema`.

use crate::Dialeto;

/// O que é de consulta no dialeto. O resto (nomes, tipos, DDL) está na
/// `titan-esquema` (T153), de onde o [`Dialeto`] vem.
pub(crate) trait DialetoDeConsulta {
    /// `ano`, `mes` e `dia_da_semana` (1 é segunda) de uma coluna `data` ou
    /// `data_hora`. A `data_hora` é lida em UTC nos três.
    fn parte_da_data(self, parte: Parte, expr: &str, data_hora: bool) -> String;
}

impl DialetoDeConsulta for Dialeto {
    fn parte_da_data(self, parte: Parte, expr: &str, data_hora: bool) -> String {
        match self {
            Dialeto::Postgres => {
                let campo = match parte {
                    Parte::Ano => "YEAR",
                    Parte::Mes => "MONTH",
                    Parte::DiaDaSemana => "ISODOW",
                };
                let fonte = if data_hora {
                    format!("{expr} AT TIME ZONE 'UTC'")
                } else {
                    expr.to_string()
                };
                format!("CAST(EXTRACT({campo} FROM {fonte}) AS BIGINT)")
            }
            // `YEAR` e `MONTH` são INT UNSIGNED no MySQL: volta ao BIGINT.
            Dialeto::Mysql => match parte {
                Parte::Ano => format!("CAST(YEAR({expr}) AS SIGNED)"),
                Parte::Mes => format!("CAST(MONTH({expr}) AS SIGNED)"),
                Parte::DiaDaSemana => format!("CAST(WEEKDAY({expr}) + 1 AS SIGNED)"),
            },
            Dialeto::Sqlite => {
                // A data é texto ISO; a data e hora, milissegundos.
                let fonte = if data_hora {
                    format!("{expr} / 1000.0, 'unixepoch'")
                } else {
                    expr.to_string()
                };
                match parte {
                    Parte::Ano => format!("CAST(strftime('%Y', {fonte}) AS INTEGER)"),
                    Parte::Mes => format!("CAST(strftime('%m', {fonte}) AS INTEGER)"),
                    Parte::DiaDaSemana => {
                        format!("((CAST(strftime('%w', {fonte}) AS INTEGER) + 6) % 7 + 1)")
                    }
                }
            }
        }
    }
}

/// Uma parte de uma data, na DSL de colunas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parte {
    Ano,
    Mes,
    DiaDaSemana,
}

/// O padrão do `LIKE` (Postgres e MySQL, com `ESCAPE '!'`) ou do `GLOB`
/// (SQLite, cujo `LIKE` não distingue maiúsculas) para `contem` e
/// `comeca_com`: o texto do programa é literal, e os curingas são só os
/// que o runtime põe.
pub(crate) fn padrao_de_texto(dialeto: Dialeto, texto: &str, prefixo: bool) -> String {
    let mut s = String::with_capacity(texto.len() + 2);
    let curinga = if dialeto == Dialeto::Sqlite { '*' } else { '%' };
    if !prefixo {
        s.push(curinga);
    }
    for c in texto.chars() {
        match (dialeto, c) {
            (Dialeto::Sqlite, '*' | '?' | '[') => {
                s.push('[');
                s.push(c);
                s.push(']');
            }
            (Dialeto::Postgres | Dialeto::Mysql, '!' | '%' | '_') => {
                s.push('!');
                s.push(c);
            }
            _ => s.push(c),
        }
    }
    s.push(curinga);
    s
}

/// As letras que a busca não distingue: cada grupo é uma letra, com as
/// maiúsculas e os acentos das línguas de alfabeto latino.
const LETRAS: [&str; 19] = [
    "aAáÁàÀâÂãÃäÄåÅāĀăĂąĄ",
    "cCçÇćĆĉĈċĊčČ",
    "dDďĎđĐ",
    "eEéÉèÈêÊëËēĒĕĔėĖęĘěĚ",
    "gGĝĜğĞġĠģĢ",
    "hHĥĤħĦ",
    "iIíÍìÌîÎïÏĩĨīĪĭĬįĮıİ",
    "jJĵĴ",
    "kKķĶ",
    "lLĺĹļĻľĽłŁ",
    "nNñÑńŃņŅňŇ",
    "oOóÓòÒôÔõÕöÖøØōŌŏŎőŐ",
    "rRŕŔŗŖřŘ",
    "sSśŚŝŜşŞšŠșȘ",
    "tTţŢťŤțȚ",
    "uUúÚùÙûÛüÜũŨūŪŭŬůŮűŰųŲ",
    "wWŵŴ",
    "yYýÝÿŸŷŶ",
    "zZźŹżŻžŽ",
];

/// O padrão do `procura`: o texto em qualquer parte da coluna, sem ligar
/// para maiúsculas, acentos nem espaços nas pontas. Cada letra vira a classe
/// das suas variantes (`[aAáÁ...]`), que o `GLOB` do SQLite e as expressões
/// regulares do Postgres e do MySQL leem do mesmo jeito: o resultado não
/// depende da colação nem do idioma do servidor. O resto do texto é literal.
pub(crate) fn padrao_de_busca(dialeto: Dialeto, texto: &str) -> String {
    let sqlite = dialeto == Dialeto::Sqlite;
    let mut s = String::from(if sqlite { "*" } else { "" });
    // Um acento separado da letra (U+0301, como o macOS às vezes manda) não
    // conta: a letra já aceita todos.
    for c in texto.trim().chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)) {
        if let Some(grupo) = LETRAS.iter().find(|g| g.contains(c)) {
            s.push_str(&format!("[{grupo}]"));
        } else if c.is_alphabetic() {
            // As outras letras (e os outros alfabetos): maiúscula e minúscula.
            let outra = uma(c.to_lowercase()).filter(|o| *o != c).or(uma(c.to_uppercase()).filter(|o| *o != c));
            match outra {
                Some(o) => s.extend(['[', c, o, ']']),
                None => s.push(c),
            }
        } else if sqlite && matches!(c, '*' | '?' | '[') {
            s.extend(['[', c, ']']);
        } else if !sqlite && c.is_ascii_punctuation() {
            s.extend(['\\', c]);
        } else {
            s.push(c);
        }
    }
    if sqlite {
        s.push('*');
    } else if s.is_empty() {
        // O MySQL recusa o padrão vazio; o começo do texto sempre existe.
        s.push('^');
    }
    s
}

/// A única letra de uma conversão, se é uma só (`ß` vira `SS`: não serve).
fn uma(mut letras: impl Iterator<Item = char>) -> Option<char> {
    let c = letras.next()?;
    letras.next().is_none().then_some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padroes_da_busca() {
        use Dialeto::{Mysql, Postgres, Sqlite};
        assert_eq!(padrao_de_busca(Sqlite, " Bç* "), "*[Bb][cCçÇćĆĉĈċĊčČ][*]*");
        for d in [Postgres, Mysql] {
            assert_eq!(padrao_de_busca(d, "x.Ж ß 9_"), "[xX]\\.[Жж] ß 9\\_");
            assert_eq!(padrao_de_busca(d, "  "), "^");
        }
        assert_eq!(padrao_de_busca(Sqlite, ""), "**");
        assert_eq!(padrao_de_busca(Postgres, "a\u{301}"), padrao_de_busca(Postgres, "Á"));
        // Cada letra está num grupo só, e com as duas formas.
        let todas: Vec<char> = LETRAS.iter().flat_map(|g| g.chars()).collect();
        assert_eq!(todas.iter().collect::<std::collections::HashSet<_>>().len(), todas.len());
        for g in LETRAS {
            for c in g.chars() {
                let outras = uma(c.to_lowercase()).into_iter().chain(uma(c.to_uppercase()));
                assert!(outras.into_iter().all(|o| g.contains(o)), "{c} em {g}");
            }
        }
    }

    #[test]
    fn padroes_escapados() {
        assert_eq!(
            padrao_de_texto(Dialeto::Postgres, "50%_a!", false),
            "%50!%!_a!!%"
        );
        assert_eq!(padrao_de_texto(Dialeto::Mysql, "ab", true), "ab%");
        assert_eq!(
            padrao_de_texto(Dialeto::Sqlite, "a*b?[c]", false),
            "*a[*]b[?][[]c]*"
        );
        assert_eq!(padrao_de_texto(Dialeto::Sqlite, "x", true), "x*");
    }
}
