//! Os tipos de coluna, os valores do programa e o que vai como parâmetro.

use titan_runtime::{Data, DataHora, Decimal};

use crate::{ErroDeBanco, TipoDb};

/// Uma coluna de uma tabela.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coluna {
    pub nome: &'static str,
    pub tipo: TipoDb,
    pub nulo: bool,
}

/// A tabela de um modelo, como o código gerado a declara (`static`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tabela {
    pub nome: &'static str,
    /// Na ordem do `SELECT`: a linha lida segue esta ordem.
    pub colunas: &'static [Coluna],
}

impl Tabela {
    pub fn coluna(&self, nome: &str) -> Option<&Coluna> {
        self.colunas.iter().find(|c| c.nome == nome)
    }
}

/// Um valor do programa, a caminho do banco ou vindo dele.
#[derive(Clone, Debug, PartialEq)]
pub enum Valor {
    Nulo,
    Inteiro(i64),
    Float(f64),
    /// Texto e variante de enum.
    Texto(String),
    Booleano(bool),
    Decimal(Decimal),
    Data(Data),
    DataHora(DataHora),
}

impl Valor {
    pub(crate) fn genero(&self) -> &'static str {
        match self {
            Valor::Nulo => "nil",
            Valor::Inteiro(_) => "integer",
            Valor::Float(_) => "float",
            Valor::Texto(_) => "string",
            Valor::Booleano(_) => "boolean",
            Valor::Decimal(_) => "decimal",
            Valor::Data(_) => "data",
            Valor::DataHora(_) => "data_hora",
        }
    }
}

/// Um parâmetro de SQL, já na forma do banco: no SQLite, o decimal é o
/// inteiro escalado, a data é o texto ISO e a data e hora são os
/// milissegundos; no Postgres e no MySQL, o decimal está nas casas da
/// coluna.
#[derive(Clone, Debug, PartialEq)]
pub enum Param {
    /// O `NULL` leva o tipo: o Postgres recusa um `NULL` de tipo errado.
    Nulo(TipoDb),
    Inteiro(i64),
    Float(f64),
    Texto(String),
    Booleano(bool),
    Decimal {
        mantissa: i128,
        casas: u32,
    },
    Data(Data),
    DataHora(DataHora),
}

/// O valor de `onde` como parâmetro do tipo `tipo`, no `dialeto`. `onde`
/// nomeia o que recebe o valor, para a mensagem de erro.
pub(crate) fn para_param(
    valor: &Valor,
    tipo: TipoDb,
    sqlite: bool,
    onde: &str,
) -> Result<Param, ErroDeBanco> {
    let errado = || {
        ErroDeBanco::Valor(format!(
            "{onde} é {}, e o valor é {}.",
            nome_do_tipo(tipo),
            valor.genero()
        ))
    };
    Ok(match (valor, tipo) {
        (Valor::Nulo, t) => Param::Nulo(t),
        (Valor::Inteiro(n), TipoDb::Id | TipoDb::Inteiro) => Param::Inteiro(*n),
        (Valor::Float(x), TipoDb::Float) => Param::Float(*x),
        (Valor::Texto(s), TipoDb::Texto { .. } | TipoDb::Enum) => Param::Texto(s.clone()),
        (Valor::Booleano(b), TipoDb::Booleano) => Param::Booleano(*b),
        (Valor::Decimal(d), TipoDb::Decimal { casas }) => {
            let mantissa = escalado(d, casas, onde)?;
            if sqlite {
                Param::Inteiro(i64::try_from(mantissa).map_err(|_| {
                    ErroDeBanco::Valor(format!(
                        "{onde}: {d} não cabe no inteiro de 64 bits que o SQLite guarda."
                    ))
                })?)
            } else {
                Param::Decimal { mantissa, casas }
            }
        }
        (Valor::Data(d), TipoDb::Data) => {
            if sqlite {
                Param::Texto(d.to_string())
            } else {
                Param::Data(*d)
            }
        }
        (Valor::DataHora(t), TipoDb::DataHora) => {
            if sqlite {
                Param::Inteiro(t.ms())
            } else {
                Param::DataHora(*t)
            }
        }
        _ => return Err(errado()),
    })
}

/// A mantissa de `d` nas `casas` da coluna. Um valor com mais casas do que
/// a coluna é erro, nos três bancos: o Postgres e o MySQL arredondariam
/// calados, cada um do seu jeito.
pub(crate) fn escalado(d: &Decimal, casas: u32, onde: &str) -> Result<i128, ErroDeBanco> {
    let fora = || {
        ErroDeBanco::Valor(format!(
            "{onde} tem {casas} casas decimais, e {d} não cabe nelas."
        ))
    };
    let (m, e) = (d.mantissa(), d.casas());
    if e <= casas {
        return 10i128
            .checked_pow(casas - e)
            .and_then(|f| m.checked_mul(f))
            .ok_or_else(fora);
    }
    let f = 10i128.pow(e - casas);
    if m % f != 0 {
        return Err(fora());
    }
    Ok(m / f)
}

/// O decimal de uma mantissa já nas casas da coluna.
pub(crate) fn de_escalado(mantissa: i128, casas: u32) -> Result<Decimal, ErroDeBanco> {
    Decimal::novo(mantissa, casas)
        .map_err(|e| ErroDeBanco::Valor(format!("o banco devolveu um decimal inválido: {e}.")))
}

pub(crate) fn nome_do_tipo(tipo: TipoDb) -> &'static str {
    match tipo {
        TipoDb::Id | TipoDb::Inteiro => "integer",
        TipoDb::Float => "float",
        TipoDb::Decimal { .. } => "decimal",
        TipoDb::Texto { .. } => "string",
        TipoDb::Booleano => "boolean",
        TipoDb::Data => "data",
        TipoDb::DataHora => "data_hora",
        TipoDb::Enum => "enum",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(s: &str) -> Decimal {
        Decimal::de_texto(s).unwrap()
    }

    #[test]
    fn decimal_nas_casas_da_coluna() {
        assert_eq!(escalado(&dec("32.9"), 2, "x").unwrap(), 3290);
        assert_eq!(escalado(&dec("32.900"), 2, "x").unwrap(), 3290);
        assert_eq!(escalado(&dec("-0.01"), 2, "x").unwrap(), -1);
        assert_eq!(escalado(&dec("7"), 0, "x").unwrap(), 7);
        assert_eq!(
            escalado(&dec("1.005"), 2, "a coluna 'valor'")
                .unwrap_err()
                .to_string(),
            "a coluna 'valor' tem 2 casas decimais, e 1.005 não cabe nelas."
        );
        assert_eq!(de_escalado(3290, 2).unwrap().to_string(), "32.90");
    }

    #[test]
    fn parametros_no_sqlite_e_nos_outros() {
        let v = Valor::Decimal(dec("1.5"));
        let t = TipoDb::Decimal { casas: 2 };
        assert_eq!(para_param(&v, t, true, "x").unwrap(), Param::Inteiro(150));
        assert_eq!(
            para_param(&v, t, false, "x").unwrap(),
            Param::Decimal {
                mantissa: 150,
                casas: 2
            }
        );
        let d = Data::nova(2026, 12, 11).unwrap();
        assert_eq!(
            para_param(&Valor::Data(d), TipoDb::Data, true, "x").unwrap(),
            Param::Texto("2026-12-11".into())
        );
        let t = DataHora::de_ms(-1).unwrap();
        assert_eq!(
            para_param(&Valor::DataHora(t), TipoDb::DataHora, true, "x").unwrap(),
            Param::Inteiro(-1)
        );
        assert_eq!(
            para_param(&Valor::Nulo, TipoDb::Data, true, "x").unwrap(),
            Param::Nulo(TipoDb::Data)
        );
        assert_eq!(
            para_param(
                &Valor::Texto("a".into()),
                TipoDb::Inteiro,
                false,
                "a coluna 'n'"
            )
            .unwrap_err()
            .to_string(),
            "a coluna 'n' é integer, e o valor é string."
        );
    }
}
