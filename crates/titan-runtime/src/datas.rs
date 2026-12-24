//! Os tipos `data` e `data_hora` do Titan (T147).
//!
//! - `data` é uma data civil, sem fuso: os dias desde 1970-01-01;
//! - `data_hora` é um instante: os milissegundos desde 1970-01-01T00:00:00Z.
//!
//! Os dois vão do ano 1 ao 9999, a faixa que os três bancos guardam. O
//! `titan-cliente` tem as mesmas contas em `datas.js` (os mesmos números, sem
//! `Date`), e o oráculo da T147 confere as duas. O fuso horário só entra na
//! capability `tempo` (`hoje`, a hora local), com o nome IANA.
//!
//! O calendário é o gregoriano proléptico, com os algoritmos `days_from_civil`
//! e `civil_from_days` de Howard Hinnant: aritmética inteira, sem tabela.

use std::fmt;

/// Uma data civil: dias desde 1970-01-01.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Data(i32);

/// Um instante: milissegundos desde 1970-01-01T00:00:00Z.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DataHora(i64);

/// 0001-01-01 e 9999-12-31, em dias desde 1970-01-01.
pub const DIA_MINIMO: i64 = -719_162;
pub const DIA_MAXIMO: i64 = 2_932_896;
const MS_POR_DIA: i64 = 86_400_000;

/// Dias desde 1970-01-01 da data `ano-mes-dia` (já conferida).
pub fn dias_de_civil(ano: i64, mes: i64, dia: i64) -> i64 {
    let y = if mes <= 2 { ano - 1 } else { ano };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if mes > 2 { mes - 3 } else { mes + 9 };
    let doy = (153 * mp + 2) / 5 + dia - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `(ano, mes, dia)` de um número de dias desde 1970-01-01.
pub fn civil_de_dias(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn bissexto(ano: i64) -> bool {
    ano % 4 == 0 && (ano % 100 != 0 || ano % 400 == 0)
}

pub fn dias_no_mes(ano: i64, mes: i64) -> i64 {
    match mes {
        2 if bissexto(ano) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn valida(ano: i64, mes: i64, dia: i64) -> bool {
    (1..=9999).contains(&ano) && (1..=12).contains(&mes) && dia >= 1 && dia <= dias_no_mes(ano, mes)
}

fn digitos(s: &str) -> Option<i64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

impl Data {
    /// O literal que o `titanc` emite, já conferido na compilação.
    pub const fn lit(dias: i32) -> Data {
        Data(dias)
    }

    /// A data `ano-mes-dia`, se ela existe entre os anos 1 e 9999.
    pub fn nova(ano: i64, mes: i64, dia: i64) -> Option<Data> {
        valida(ano, mes, dia).then(|| Data(dias_de_civil(ano, mes, dia) as i32))
    }

    /// A data a `dias` de 1970-01-01, se cabe na faixa.
    pub fn de_dias(dias: i64) -> Option<Data> {
        (DIA_MINIMO..=DIA_MAXIMO)
            .contains(&dias)
            .then_some(Data(dias as i32))
    }

    pub fn dias(self) -> i64 {
        self.0 as i64
    }

    pub fn civil(self) -> (i64, i64, i64) {
        civil_de_dias(self.0 as i64)
    }

    /// Dia da semana ISO: 1 é segunda, 7 é domingo (1970-01-01 foi quinta).
    pub fn dia_da_semana(self) -> i64 {
        (self.0 as i64 + 3).rem_euclid(7) + 1
    }

    /// Lê `AAAA-MM-DD`, com o ano em quatro dígitos.
    pub fn de_texto(texto: &str) -> Option<Data> {
        let b = texto.as_bytes();
        if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
            return None;
        }
        Data::nova(
            digitos(&texto[0..4])?,
            digitos(&texto[5..7])?,
            digitos(&texto[8..10])?,
        )
    }

    /// A data com `n` dias a mais (ou a menos).
    pub fn soma_dias(self, n: i64) -> Option<Data> {
        Data::de_dias(self.dias().checked_add(n)?)
    }

    /// A data com `n` meses a mais; o dia que não existe no mês de chegada
    /// vira o último dia dele (31/01 + 1 mês = 28 ou 29/02).
    pub fn soma_meses(self, n: i64) -> Option<Data> {
        let (a, m, d) = self.civil();
        let total = a.checked_mul(12)?.checked_add(m - 1)?.checked_add(n)?;
        let (ano, mes) = (total.div_euclid(12), total.rem_euclid(12) + 1);
        if !(1..=9999).contains(&ano) {
            return None;
        }
        Data::nova(ano, mes, d.min(dias_no_mes(ano, mes)))
    }

    pub fn inicio_do_mes(self) -> Data {
        let (a, m, _) = self.civil();
        Data(dias_de_civil(a, m, 1) as i32)
    }

    /// `aaaa`, `mm` e `dd` trocados pelo ano, mês e dia; o resto fica.
    pub fn formata(self, molde: &str) -> String {
        let (a, m, d) = self.civil();
        substitui(
            molde,
            &[
                ("aaaa", format!("{a:04}")),
                ("mm", format!("{m:02}")),
                ("dd", format!("{d:02}")),
            ],
        )
    }
}

/// Troca as marcas do molde, da esquerda para a direita, sem reler o que já
/// foi trocado.
pub fn substitui(molde: &str, marcas: &[(&str, String)]) -> String {
    let mut saida = String::new();
    let mut resto = molde;
    'fora: while !resto.is_empty() {
        for (marca, valor) in marcas {
            if let Some(depois) = resto.strip_prefix(marca) {
                saida.push_str(valor);
                resto = depois;
                continue 'fora;
            }
        }
        let c = resto.chars().next().expect("resto não vazio");
        saida.push(c);
        resto = &resto[c.len_utf8()..];
    }
    saida
}

impl fmt::Display for Data {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (a, m, d) = self.civil();
        write!(f, "{a:04}-{m:02}-{d:02}")
    }
}

/// 0001-01-01T00:00:00.000Z e 9999-12-31T23:59:59.999Z.
pub const MS_MINIMO: i64 = DIA_MINIMO * MS_POR_DIA;
pub const MS_MAXIMO: i64 = (DIA_MAXIMO + 1) * MS_POR_DIA - 1;

impl DataHora {
    /// O literal que o `titanc` emite, já conferido na compilação.
    pub const fn lit(ms: i64) -> DataHora {
        DataHora(ms)
    }

    pub fn de_ms(ms: i64) -> Option<DataHora> {
        (MS_MINIMO..=MS_MAXIMO)
            .contains(&ms)
            .then_some(DataHora(ms))
    }

    pub fn ms(self) -> i64 {
        self.0
    }

    /// A data em UTC.
    pub fn data_utc(self) -> Data {
        Data(self.0.div_euclid(MS_POR_DIA) as i32)
    }

    /// `(hora, minuto, segundo, milissegundo)` em UTC.
    pub fn hora_utc(self) -> (i64, i64, i64, i64) {
        let ms = self.0.rem_euclid(MS_POR_DIA);
        (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
    }

    pub fn soma_segundos(self, n: i64) -> Option<DataHora> {
        DataHora::de_ms(self.0.checked_add(n.checked_mul(1000)?)?)
    }

    /// Lê o RFC 3339: `AAAA-MM-DDTHH:MM:SS`, fração opcional (cortada no
    /// milissegundo) e `Z` ou `±HH:MM`. O `T` pode ser `t` ou espaço, como o
    /// RFC permite.
    pub fn de_texto(texto: &str) -> Option<DataHora> {
        let b = texto.as_bytes();
        if b.len() < 20 || !matches!(b[10], b'T' | b't' | b' ') || b[13] != b':' || b[16] != b':' {
            return None;
        }
        let data = Data::de_texto(&texto[0..10])?;
        let (h, mi, s) = (
            digitos(&texto[11..13])?,
            digitos(&texto[14..16])?,
            digitos(&texto[17..19])?,
        );
        if h > 23 || mi > 59 || s > 59 {
            return None;
        }
        let mut resto = &texto[19..];
        let mut ms = 0;
        if let Some(fracao) = resto.strip_prefix('.') {
            let n = fracao.bytes().take_while(u8::is_ascii_digit).count();
            if n == 0 || n > 9 {
                return None;
            }
            let tres = format!("{:0<3}", &fracao[..n.min(3)]);
            ms = digitos(&tres)?;
            resto = &fracao[n..];
        }
        let deslocamento = match resto {
            "Z" | "z" => 0,
            _ => {
                let rb = resto.as_bytes();
                if rb.len() != 6 || !matches!(rb[0], b'+' | b'-') || rb[3] != b':' {
                    return None;
                }
                let (oh, om) = (digitos(&resto[1..3])?, digitos(&resto[4..6])?);
                if oh > 23 || om > 59 {
                    return None;
                }
                let minutos = oh * 60 + om;
                if rb[0] == b'-' { -minutos } else { minutos }
            }
        };
        let local = data.dias() * MS_POR_DIA + ((h * 60 + mi) * 60 + s) * 1000 + ms;
        DataHora::de_ms(local - deslocamento * 60_000)
    }
}

impl fmt::Display for DataHora {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (h, mi, s, ms) = self.hora_utc();
        write!(f, "{}T{h:02}:{mi:02}:{s:02}.{ms:03}Z", self.data_utc())
    }
}

// ---- JSON (T147) --------------------------------------------------------------

#[cfg(feature = "serde")]
mod serde_impl {
    use super::*;

    impl serde::Serialize for Data {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            s.collect_str(self)
        }
    }

    impl serde::Serialize for DataHora {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            s.collect_str(self)
        }
    }

    struct Visitante<T>(&'static str, fn(&str) -> Option<T>);

    impl<T> serde::de::Visitor<'_> for Visitante<T> {
        type Value = T;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.0)
        }
        fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<T, E> {
            (self.1)(v).ok_or_else(|| E::invalid_value(serde::de::Unexpected::Str(v), &self))
        }
    }

    impl<'de> serde::Deserialize<'de> for Data {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Data, D::Error> {
            d.deserialize_str(Visitante(
                "uma data em texto (\"2026-12-11\")",
                Data::de_texto,
            ))
        }
    }

    impl<'de> serde::Deserialize<'de> for DataHora {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<DataHora, D::Error> {
            d.deserialize_str(Visitante(
                "uma data e hora em texto (\"2026-12-11T13:45:00Z\")",
                DataHora::de_texto,
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ida_e_volta_do_calendario_em_toda_a_faixa() {
        assert_eq!(dias_de_civil(1970, 1, 1), 0);
        assert_eq!(dias_de_civil(1, 1, 1), DIA_MINIMO);
        assert_eq!(dias_de_civil(9999, 12, 31), DIA_MAXIMO);
        let mut anterior = None;
        for z in (DIA_MINIMO..=DIA_MAXIMO).step_by(97) {
            let (a, m, d) = civil_de_dias(z);
            assert!(valida(a, m, d), "{z}: {a}-{m}-{d}");
            assert_eq!(dias_de_civil(a, m, d), z);
            if let Some(p) = anterior {
                assert!(z > p);
            }
            anterior = Some(z);
        }
    }

    #[test]
    fn datas_validas_texto_e_semana() {
        assert_eq!(Data::nova(2024, 2, 29).unwrap().to_string(), "2024-02-29");
        assert!(Data::nova(2023, 2, 29).is_none());
        assert!(Data::nova(1900, 2, 29).is_none());
        assert!(Data::nova(2000, 2, 29).is_some());
        assert!(Data::nova(0, 1, 1).is_none());
        assert!(Data::nova(10000, 1, 1).is_none());
        assert_eq!(Data::de_texto("1969-12-31").unwrap().dias(), -1);
        for ruim in [
            "2026-1-01",
            "2026-13-01",
            "26-01-01",
            "2026/01/01",
            "2026-01-32",
            "+026-01-01",
        ] {
            assert!(Data::de_texto(ruim).is_none(), "{ruim}");
        }
        // 2026-12-11 é sexta.
        assert_eq!(Data::nova(2026, 12, 11).unwrap().dia_da_semana(), 5);
        assert_eq!(Data::nova(1970, 1, 1).unwrap().dia_da_semana(), 4);
        assert_eq!(Data::nova(1969, 12, 28).unwrap().dia_da_semana(), 7);
    }

    #[test]
    fn contas_de_data() {
        let d = Data::nova(2024, 1, 31).unwrap();
        assert_eq!(d.soma_meses(1).unwrap().to_string(), "2024-02-29");
        assert_eq!(d.soma_meses(13).unwrap().to_string(), "2025-02-28");
        assert_eq!(d.soma_meses(-2).unwrap().to_string(), "2023-11-30");
        assert_eq!(d.soma_dias(366).unwrap().to_string(), "2025-01-31");
        assert_eq!(d.inicio_do_mes().to_string(), "2024-01-01");
        assert_eq!(d.formata("dd/mm/aaaa"), "31/01/2024");
        assert!(Data::nova(9999, 12, 31).unwrap().soma_dias(1).is_none());
    }

    #[test]
    fn data_hora_em_texto_e_de_volta() {
        let t = DataHora::de_texto("2026-12-11T13:45:00.1234Z").unwrap();
        assert_eq!(t.to_string(), "2026-12-11T13:45:00.123Z");
        let t = DataHora::de_texto("2026-12-11T10:45:00-03:00").unwrap();
        assert_eq!(t.to_string(), "2026-12-11T13:45:00.000Z");
        let t = DataHora::de_texto("1969-12-31T23:59:59.999Z").unwrap();
        assert_eq!(t.ms(), -1);
        assert_eq!(t.data_utc().to_string(), "1969-12-31");
        for ruim in [
            "2026-12-11T13:45:00",
            "2026-12-11T24:00:00Z",
            "2026-12-11T13:45:00.Z",
            "2026-12-11T13:45:00+0300",
            "2026-12-11X13:45:00Z",
        ] {
            assert!(DataHora::de_texto(ruim).is_none(), "{ruim}");
        }
        assert!(DataHora::de_texto("0001-01-01T00:00:00+00:01").is_none());
    }
}
