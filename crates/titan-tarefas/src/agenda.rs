//! Quando uma tarefa agendada roda (T179).
//!
//! - `a_cada "1h"`: nos múltiplos do intervalo desde 1970 em UTC (a hora
//!   cheia, no exemplo). O instante não depende de quando o processo subiu,
//!   e por isso toda réplica calcula o mesmo;
//! - `todo_dia "03:00"`: às 3 h do fuso de `TITAN_FUSO`. No dia em que o
//!   relógio pula essa hora (o começo do horário de verão), roda na hora
//!   que veio no lugar; no dia em que ela se repete, roda na primeira.

use jiff::civil::Time;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};

/// Quando uma tarefa roda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quando {
    /// Só quando o programa a põe na fila: `tarefa("nome", ...)`.
    Fila,
    /// `a_cada`, em segundos.
    ACada(i64),
    /// `todo_dia`, a hora e o minuto.
    TodoDia(i8, i8),
}

impl Quando {
    /// A última vez até `agora` e a próxima depois dele, em milissegundos.
    /// `None` para a tarefa que não é agendada.
    pub(crate) fn vezes(self, agora: i64, fuso: &TimeZone) -> Option<(i64, i64)> {
        match self {
            Quando::Fila => None,
            Quando::ACada(segundos) => {
                let passo = segundos.checked_mul(1000).filter(|p| *p > 0)?;
                let ultima = agora.div_euclid(passo) * passo;
                Some((ultima, ultima + passo))
            }
            Quando::TodoDia(hora, minuto) => {
                let hora = Time::new(hora, minuto, 0, 0).ok()?;
                let hoje = Timestamp::from_millisecond(agora).ok()?.to_zoned_datetime(fuso.clone()).date();
                let no_dia = |dias: i64| -> Option<i64> {
                    let dia = hoje.checked_add(dias.days()).ok()?;
                    Some(dia.to_datetime(hora).to_zoned_datetime(fuso.clone()).ok()?.timestamp().as_millisecond())
                };
                let de_hoje = no_dia(0)?;
                if de_hoje <= agora { Some((de_hoje, no_dia(1)?)) } else { Some((no_dia(-1)?, de_hoje)) }
            }
        }
    }
}

/// O fuso de `TITAN_FUSO` (um nome IANA), ou UTC.
pub(crate) fn fuso_do_ambiente() -> Result<TimeZone, String> {
    match std::env::var("TITAN_FUSO") {
        Err(_) => Ok(TimeZone::UTC),
        Ok(nome) => fuso(&nome),
    }
}

fn fuso(nome: &str) -> Result<TimeZone, String> {
    TimeZone::get(nome.trim()).map_err(|_| {
        format!("TITAN_FUSO: '{nome}' não é um fuso conhecido; use um nome IANA, como America/Sao_Paulo ou UTC.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(texto: &str) -> i64 {
        texto.parse::<Timestamp>().expect("instante").as_millisecond()
    }

    #[test]
    fn a_cada_segue_o_relogio_e_nao_a_subida() {
        let hora = Quando::ACada(3600);
        for agora in ["2026-12-22T10:00:00Z", "2026-12-22T10:00:00.001Z", "2026-12-22T10:59:59.999Z"] {
            assert_eq!(
                hora.vezes(ms(agora), &TimeZone::UTC),
                Some((ms("2026-12-22T10:00:00Z"), ms("2026-12-22T11:00:00Z"))),
                "{agora}"
            );
        }
        assert_eq!(Quando::Fila.vezes(0, &TimeZone::UTC), None);
        assert_eq!(Quando::ACada(0).vezes(0, &TimeZone::UTC), None);
    }

    #[test]
    fn todo_dia_na_hora_do_fuso() {
        let sp = fuso("America/Sao_Paulo").expect("fuso");
        let tres = Quando::TodoDia(3, 0);
        let vezes = |agora: &str| tres.vezes(ms(agora), &sp);
        // 3 h em São Paulo são 6 h em UTC.
        assert_eq!(vezes("2026-12-22T05:59:59Z"), Some((ms("2026-12-21T06:00:00Z"), ms("2026-12-22T06:00:00Z"))));
        assert_eq!(vezes("2026-12-22T06:00:00Z"), Some((ms("2026-12-22T06:00:00Z"), ms("2026-12-23T06:00:00Z"))));
        // À noite, o dia em UTC já é outro; o de São Paulo, não.
        assert_eq!(vezes("2026-12-23T02:00:00Z"), Some((ms("2026-12-22T06:00:00Z"), ms("2026-12-23T06:00:00Z"))));
    }

    #[test]
    fn todo_dia_no_horario_de_verao() {
        let ny = fuso("America/New_York").expect("fuso");
        // 08/03/2026: o relógio pula das 2 h para as 3 h.
        let v = Quando::TodoDia(2, 30).vezes(ms("2026-03-08T12:00:00Z"), &ny).expect("vezes");
        assert_eq!(v, (ms("2026-03-08T07:30:00Z"), ms("2026-03-09T06:30:00Z")));
        // 01/11/2026: a 1 h se repete, e vale a primeira.
        let v = Quando::TodoDia(1, 30).vezes(ms("2026-11-01T12:00:00Z"), &ny).expect("vezes");
        assert_eq!(v, (ms("2026-11-01T05:30:00Z"), ms("2026-11-02T06:30:00Z")));
    }

    #[test]
    fn fuso_errado_diz_como_e() {
        for errado in ["Sao_Paulo", "+03:00", ""] {
            assert!(fuso(errado).expect_err(errado).contains("não é um fuso conhecido"), "{errado}");
        }
        assert!(fuso("UTC").is_ok());
    }
}
