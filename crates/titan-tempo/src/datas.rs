//! As funções de data da capability `tempo` (T147).
//!
//! O calendário é o de [`titan_runtime::datas`]; o fuso só entra em
//! [`hoje`], [`data_local`] e [`formata_local`], pelo `jiff`, com o tzdb do
//! sistema e o embutido como reserva (a imagem mínima de um contêiner não
//! tem `/usr/share/zoneinfo`). O navegador faz o mesmo com o `Intl`
//! (`tempo.js`), e o oráculo da T147 confere os dois.
//!
//! Data impossível, conta que sai da faixa e fuso desconhecido abortam com a
//! mensagem: são erros do programa, como a divisão por zero do `decimal`.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use titan_runtime::datas::substitui;
use titan_runtime::{Data, DataHora, abortar};

const FAIXA: &str = "a data sai da faixa dos anos 1 a 9999";

fn na_faixa<T>(funcao: &str, valor: Option<T>) -> T {
    valor.unwrap_or_else(|| abortar(&format!("tempo.{funcao}: {FAIXA}.")))
}

/// Só nomes IANA (`America/Sao_Paulo`, `Etc/GMT+3`, `UTC`): o `Intl` aceita
/// também deslocamentos (`+03:00`), e o `jiff` não; recusar nos dois mantém
/// os dois alvos iguais.
fn nome_iana(nome: &str) -> bool {
    nome.starts_with(|c: char| c.is_ascii_alphabetic())
        && nome
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '/' | '+' | '-'))
}

fn fuso(funcao: &str, nome: &str) -> TimeZone {
    nome_iana(nome)
        .then(|| TimeZone::get(nome).ok())
        .flatten()
        .unwrap_or_else(|| {
            abortar(&format!(
                "tempo.{funcao}: '{nome}' não é um fuso conhecido; use um nome IANA, como \
                 \"America/Sao_Paulo\"."
            ))
        })
}

/// `(data, hora, minuto, segundo)` do instante `t` no fuso.
fn local(funcao: &str, t: DataHora, nome: &str) -> (Data, i64, i64, i64) {
    let tz = fuso(funcao, nome);
    let instante = Timestamp::from_millisecond(t.ms()).expect("a faixa da data_hora cabe no jiff");
    let dt = tz.to_datetime(instante);
    let data = na_faixa(
        funcao,
        Data::nova(dt.year().into(), dt.month().into(), dt.day().into()),
    );
    (
        data,
        dt.hour().into(),
        dt.minute().into(),
        dt.second().into(),
    )
}

/// `tempo.agora()`: o instante atual.
pub fn agora() -> DataHora {
    na_faixa("agora", DataHora::de_ms(Timestamp::now().as_millisecond()))
}

/// `tempo.hoje(fuso)`: a data de agora no fuso.
pub fn hoje(nome: &str) -> Data {
    local("hoje", agora(), nome).0
}

/// `tempo.data(ano, mes, dia)`.
pub fn data(ano: i64, mes: i64, dia: i64) -> Data {
    Data::nova(ano, mes, dia).unwrap_or_else(|| {
        abortar(&format!(
            "tempo.data: {ano}-{mes}-{dia} não é uma data entre os anos 1 e 9999."
        ))
    })
}

pub fn data_de_texto(texto: &str) -> Option<Data> {
    Data::de_texto(texto)
}

pub fn data_hora_de_texto(texto: &str) -> Option<DataHora> {
    DataHora::de_texto(texto)
}

pub fn ano(d: Data) -> i64 {
    d.civil().0
}

pub fn mes(d: Data) -> i64 {
    d.civil().1
}

pub fn dia(d: Data) -> i64 {
    d.civil().2
}

/// 1 é segunda, 7 é domingo (ISO 8601).
pub fn dia_da_semana(d: Data) -> i64 {
    d.dia_da_semana()
}

pub fn soma_dias(d: Data, n: i64) -> Data {
    na_faixa("soma_dias", d.soma_dias(n))
}

/// O dia que não existe no mês de chegada vira o último dele.
pub fn soma_meses(d: Data, n: i64) -> Data {
    na_faixa("soma_meses", d.soma_meses(n))
}

/// Os dias de `a` até `b` (negativo se `b` vem antes).
pub fn dias_entre(a: Data, b: Data) -> i64 {
    b.dias() - a.dias()
}

pub fn inicio_do_mes(d: Data) -> Data {
    d.inicio_do_mes()
}

/// `aaaa`, `mm` e `dd` trocados: `formata(d, "dd/mm/aaaa")`.
pub fn formata(d: Data, molde: &str) -> String {
    d.formata(molde)
}

/// `tempo.data_local(t, fuso)`: a data do instante no fuso.
pub fn data_local(t: DataHora, nome: &str) -> Data {
    local("data_local", t, nome).0
}

/// `tempo.formata_local(t, fuso, molde)`: `aaaa mm dd hh mi ss` no fuso.
pub fn formata_local(t: DataHora, nome: &str, molde: &str) -> String {
    let (d, hora, minuto, segundo) = local("formata_local", t, nome);
    let (a, m, dia) = d.civil();
    substitui(
        molde,
        &[
            ("aaaa", format!("{a:04}")),
            ("mm", format!("{m:02}")),
            ("dd", format!("{dia:02}")),
            ("hh", format!("{hora:02}")),
            ("mi", format!("{minuto:02}")),
            ("ss", format!("{segundo:02}")),
        ],
    )
}

pub fn soma_segundos(t: DataHora, n: i64) -> DataHora {
    na_faixa("soma_segundos", t.soma_segundos(n))
}

/// Os segundos inteiros de `a` até `b`, cortando a fração.
pub fn segundos_entre(a: DataHora, b: DataHora) -> i64 {
    (b.ms() - a.ms()) / 1000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuso_e_formatacao() {
        let t = data_hora_de_texto("2026-12-11T01:30:00Z").unwrap();
        assert_eq!(data_local(t, "America/Sao_Paulo").to_string(), "2026-12-10");
        assert_eq!(data_local(t, "Asia/Kolkata").to_string(), "2026-12-11");
        assert_eq!(
            formata_local(t, "Asia/Kolkata", "dd/mm/aaaa hh:mi:ss"),
            "11/12/2026 07:00:00"
        );
        assert_eq!(segundos_entre(t, soma_segundos(t, -90)), -90);
        let zero = DataHora::de_ms(0).unwrap();
        assert_eq!(segundos_entre(zero, DataHora::de_ms(1999).unwrap()), 1);
        assert_eq!(segundos_entre(zero, DataHora::de_ms(-1999).unwrap()), -1);
        assert!(nome_iana("Etc/GMT+3"));
        assert!(!nome_iana("+03:00"));
        assert!(!nome_iana("../etc/passwd"));
    }

    #[test]
    fn o_tzdb_embutido_responde_sem_o_do_sistema() {
        let db = jiff::tz::TimeZoneDatabase::bundled();
        let tz = db
            .get("America/Sao_Paulo")
            .expect("o tzdb embutido tem o fuso");
        let t = Timestamp::from_millisecond(0).unwrap();
        assert_eq!(tz.to_datetime(t).hour(), 21);
    }
}
