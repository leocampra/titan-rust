//! O tipo `decimal` do Titan (T146): ponto fixo exato.
//!
//! O valor é `m / 10^e`, com a mantissa `m` em `i128` e a escala `e` (casas)
//! de 0 a [`MAX_CASAS`]. O `titan-cliente` tem a mesma aritmética sobre
//! `BigInt` (`decimal.js`), e o oráculo da T146 confere as duas, caso a caso.
//! Por isso as regras abaixo são escritas para serem repetíveis, não para
//! serem espertas:
//!
//! - `+` e `-` alinham as escalas pela maior; `*` soma as escalas. Os três
//!   são exatos. Uma escala acima de [`MAX_CASAS`] perde primeiro os zeros
//!   do fim e, se ainda passar, é arredondada para [`MAX_CASAS`] (meio para
//!   o par);
//! - não há `/`: [`Decimal::divide`] pede as casas, e [`Decimal::arredonda`]
//!   também. O arredondamento é sempre **meio para o par** (ABNT NBR 5891);
//! - a igualdade e a ordem são pelo valor: `32.9 == 32.90`. A escala só
//!   aparece no texto (`32.90` continua `"32.90"`);
//! - uma mantissa que não cabe em `i128` é erro em português, nunca um
//!   valor errado.

use std::cmp::Ordering;
use std::fmt;

/// Casas máximas de um `decimal`. É o limite do `NUMERIC` do MySQL (30) com
/// folga, e deixa a parte fracionária de qualquer valor caber em `i128`
/// depois de alinhada.
pub const MAX_CASAS: u32 = 28;

const POT10: [i128; 39] = {
    let mut t = [1i128; 39];
    let mut i = 1;
    while i < 39 {
        t[i] = t[i - 1] * 10;
        i += 1;
    }
    t
};

fn pot10(n: u32) -> Option<i128> {
    POT10.get(n as usize).copied()
}

/// Um valor `decimal`: `m / 10^e`.
#[derive(Clone, Copy, Debug)]
pub struct Decimal {
    m: i128,
    e: u32,
}

/// O erro de uma operação com `decimal`, em português, para o
/// `titan_runtime::abortar` (ou para o `Result` de quem lê texto).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroDecimal(pub String);

impl fmt::Display for ErroDecimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn fora_da_faixa(operacao: &str) -> ErroDecimal {
    ErroDecimal(format!(
        "decimal fora da faixa em {operacao}: o resultado passa de 38 dígitos."
    ))
}

/// Divide `n` por `d` (> 0) arredondando o quociente meio para o par.
fn divide_meio_par(n: i128, d: i128) -> i128 {
    debug_assert!(d > 0);
    let q = n.div_euclid(d);
    let r = n.rem_euclid(d); // 0 <= r < d, e n = q*d + r
    // Compara r com d - r sem estourar: r*2 pode passar do i128 se d for
    // enorme, mas r < d, então d - r > 0 e a comparação é direta.
    match r.cmp(&(d - r)) {
        Ordering::Less => q,
        Ordering::Greater => q + 1,
        Ordering::Equal => {
            if q.rem_euclid(2) == 0 {
                q
            } else {
                q + 1
            }
        }
    }
}

impl Decimal {
    pub const ZERO: Decimal = Decimal { m: 0, e: 0 };

    /// `m / 10^e`. Recusa escala acima de [`MAX_CASAS`].
    pub fn novo(m: i128, e: u32) -> Result<Decimal, ErroDecimal> {
        if e > MAX_CASAS {
            return Err(ErroDecimal(format!(
                "um decimal tem no máximo {MAX_CASAS} casas, e este teria {e}."
            )));
        }
        Ok(Decimal { m, e })
    }

    pub fn de_inteiro(n: i64) -> Decimal {
        Decimal { m: n as i128, e: 0 }
    }

    /// Um literal do programa: o checker já conferiu mantissa e escala.
    pub const fn lit(m: i128, e: u32) -> Decimal {
        Decimal { m, e }
    }

    pub fn mantissa(&self) -> i128 {
        self.m
    }

    pub fn casas(&self) -> u32 {
        self.e
    }

    /// Lê o texto canônico: `-?\d+(\.\d+)?`. Nada de expoente, de `+`, de
    /// espaço ou de vírgula: quem lê um formulário em pt-BR troca a vírgula
    /// antes, de propósito.
    pub fn de_texto(texto: &str) -> Result<Decimal, ErroDecimal> {
        let invalido = || {
            ErroDecimal(format!(
                "'{texto}' não é um decimal: escreva só dígitos, com '.' antes das casas \
                 (por exemplo, \"32.90\")."
            ))
        };
        let (negativo, resto) = match texto.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, texto),
        };
        let (inteira, fracao) = match resto.split_once('.') {
            Some((i, f)) => (i, f),
            None => (resto, ""),
        };
        if inteira.is_empty()
            || !inteira.bytes().all(|b| b.is_ascii_digit())
            || !fracao.bytes().all(|b| b.is_ascii_digit())
            || (resto.contains('.') && fracao.is_empty())
        {
            return Err(invalido());
        }
        let e = fracao.len() as u32;
        if e > MAX_CASAS {
            return Err(ErroDecimal(format!(
                "'{texto}' tem {e} casas, e um decimal tem no máximo {MAX_CASAS}."
            )));
        }
        let mut m: i128 = 0;
        for b in inteira.bytes().chain(fracao.bytes()) {
            m = m
                .checked_mul(10)
                .and_then(|m| m.checked_add((b - b'0') as i128))
                .ok_or_else(|| fora_da_faixa("a leitura"))?;
        }
        Ok(Decimal {
            m: if negativo { -m } else { m },
            e,
        })
    }

    /// Leva a escala a `e` (>= a atual), sem mudar o valor.
    fn na_escala(&self, e: u32, operacao: &str) -> Result<i128, ErroDecimal> {
        debug_assert!(e >= self.e);
        pot10(e - self.e)
            .and_then(|p| self.m.checked_mul(p))
            .ok_or_else(|| fora_da_faixa(operacao))
    }

    /// Tira os zeros do fim até a escala `minima`.
    fn sem_zeros_ate(mut self, minima: u32) -> Decimal {
        while self.e > minima && self.m % 10 == 0 {
            self.m /= 10;
            self.e -= 1;
        }
        self
    }

    /// Ajusta uma escala grande demais: primeiro os zeros do fim, depois o
    /// arredondamento para [`MAX_CASAS`].
    fn limitado(self) -> Decimal {
        if self.e <= MAX_CASAS {
            return self;
        }
        let d = self.sem_zeros_ate(MAX_CASAS);
        if d.e <= MAX_CASAS {
            return d;
        }
        // e - MAX_CASAS <= 28 + 28 - 28: cabe na tabela.
        let p = POT10[(d.e - MAX_CASAS) as usize];
        Decimal {
            m: divide_meio_par(d.m, p),
            e: MAX_CASAS,
        }
    }

    pub fn soma(&self, outro: &Decimal) -> Result<Decimal, ErroDecimal> {
        let e = self.e.max(outro.e);
        let a = self.na_escala(e, "uma soma")?;
        let b = outro.na_escala(e, "uma soma")?;
        let m = a.checked_add(b).ok_or_else(|| fora_da_faixa("uma soma"))?;
        Ok(Decimal { m, e })
    }

    pub fn subtrai(&self, outro: &Decimal) -> Result<Decimal, ErroDecimal> {
        let e = self.e.max(outro.e);
        let a = self.na_escala(e, "uma subtração")?;
        let b = outro.na_escala(e, "uma subtração")?;
        let m = a
            .checked_sub(b)
            .ok_or_else(|| fora_da_faixa("uma subtração"))?;
        Ok(Decimal { m, e })
    }

    pub fn multiplica(&self, outro: &Decimal) -> Result<Decimal, ErroDecimal> {
        let m = self
            .m
            .checked_mul(outro.m)
            .ok_or_else(|| fora_da_faixa("uma multiplicação"))?;
        Ok(Decimal {
            m,
            e: self.e + outro.e,
        }
        .limitado())
    }

    pub fn negativo(&self) -> Result<Decimal, ErroDecimal> {
        let m = self
            .m
            .checked_neg()
            .ok_or_else(|| fora_da_faixa("uma negação"))?;
        Ok(Decimal { m, e: self.e })
    }

    /// O valor com exatamente `casas` casas, arredondado meio para o par.
    pub fn arredonda(&self, casas: i64) -> Result<Decimal, ErroDecimal> {
        let casas = casas_validas(casas)?;
        if casas >= self.e {
            let m = self.na_escala(casas, "um arredondamento")?;
            return Ok(Decimal { m, e: casas });
        }
        let p = POT10[(self.e - casas) as usize];
        Ok(Decimal {
            m: divide_meio_par(self.m, p),
            e: casas,
        })
    }

    /// `self / divisor` com exatamente `casas` casas, arredondado meio para o
    /// par. O resultado é o quociente exato arredondado uma vez só.
    pub fn divide(&self, divisor: &Decimal, casas: i64) -> Result<Decimal, ErroDecimal> {
        let casas = casas_validas(casas)?;
        if divisor.m == 0 {
            return Err(ErroDecimal("divisão de decimal por zero.".to_string()));
        }
        // a/b * 10^c = (ma * 10^(eb + c)) / (mb * 10^ea)
        let n = pot10(divisor.e + casas)
            .and_then(|p| self.m.checked_mul(p))
            .ok_or_else(|| fora_da_faixa("uma divisão"))?;
        let d = pot10(self.e)
            .and_then(|p| divisor.m.checked_mul(p))
            .ok_or_else(|| fora_da_faixa("uma divisão"))?;
        let (n, d) = if d < 0 {
            (
                n.checked_neg()
                    .ok_or_else(|| fora_da_faixa("uma divisão"))?,
                d.checked_neg()
                    .ok_or_else(|| fora_da_faixa("uma divisão"))?,
            )
        } else {
            (n, d)
        };
        Ok(Decimal {
            m: divide_meio_par(n, d),
            e: casas,
        })
    }

    /// O float mais próximo (o mesmo que o `Number("...")` do JS daria).
    pub fn para_float(&self) -> f64 {
        self.to_string()
            .parse()
            .expect("o texto canônico de um decimal é um float válido")
    }

    /// Ordem pelo valor, sem alinhar as escalas (que poderia estourar).
    pub fn compara(&self, outro: &Decimal) -> Ordering {
        // Parte inteira e fração separadas: a fração, alinhada em
        // MAX_CASAS casas, cabe em i128 (< 10^28).
        let (ia, fa) = self.partes();
        let (ib, fb) = outro.partes();
        ia.cmp(&ib).then(fa.cmp(&fb))
    }

    /// (parte inteira por baixo, fração em MAX_CASAS casas, 0 <= fração).
    fn partes(&self) -> (i128, i128) {
        let p = POT10[self.e as usize];
        let inteira = self.m.div_euclid(p);
        let fracao = self.m.rem_euclid(p) * POT10[(MAX_CASAS - self.e) as usize];
        (inteira, fracao)
    }
}

// ---- JSON (T146) -------------------------------------------------------------
//
// No JSON, o decimal é a string canônica: um número JSON perderia precisão no
// navegador, que lê todo número como float. Só a string é aceita na volta.

#[cfg(feature = "serde")]
impl serde::Serialize for Decimal {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for Decimal {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Decimal, D::Error> {
        struct Visitante;
        impl serde::de::Visitor<'_> for Visitante {
            type Value = Decimal;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("um decimal em texto (\"32.90\")")
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Decimal, E> {
                Decimal::de_texto(v)
                    .map_err(|_| E::invalid_value(serde::de::Unexpected::Str(v), &self))
            }
        }
        d.deserialize_str(Visitante)
    }
}

// ---- o que o código gerado chama ------------------------------------------
//
// As operações do programa: o erro aborta com a mensagem em português, como
// o estouro de integer. São estas que a capability `decimal` e os operadores
// emitem.

fn ou_aborta<T>(r: Result<T, ErroDecimal>) -> T {
    r.unwrap_or_else(|e| crate::abortar(&e.0))
}

/// `a + b`.
pub fn soma(a: Decimal, b: Decimal) -> Decimal {
    ou_aborta(a.soma(&b))
}

/// `a - b`.
pub fn subtrai(a: Decimal, b: Decimal) -> Decimal {
    ou_aborta(a.subtrai(&b))
}

/// `a * b`.
pub fn multiplica(a: Decimal, b: Decimal) -> Decimal {
    ou_aborta(a.multiplica(&b))
}

/// `-a`.
pub fn negativo(a: Decimal) -> Decimal {
    ou_aborta(a.negativo())
}

/// `decimal.arredonda(x, casas)`.
pub fn arredonda(x: Decimal, casas: i64) -> Decimal {
    ou_aborta(x.arredonda(casas))
}

/// `decimal.divide(a, b, casas)`.
pub fn divide(a: Decimal, b: Decimal, casas: i64) -> Decimal {
    ou_aborta(a.divide(&b, casas))
}

/// `decimal.de_texto(s)`: `nil` no que não é o texto canônico.
pub fn de_texto(s: &str) -> Option<Decimal> {
    Decimal::de_texto(s).ok()
}

/// `decimal.para_inteiro(x)`: só um valor sem fração, que caiba em integer.
pub fn para_inteiro(x: Decimal) -> i64 {
    let (inteira, fracao) = x.partes();
    if fracao != 0 {
        crate::abortar(&format!(
            "decimal.para_inteiro: {x} tem fração; arredonde antes com decimal.arredonda(x, 0)."
        ));
    }
    i64::try_from(inteira).unwrap_or_else(|_| {
        crate::abortar(&format!("decimal.para_inteiro: {x} não cabe num integer."))
    })
}

/// `decimal.formata(x, casas, separador_decimal, separador_de_milhar)`:
/// `formata(x, 2, ",", ".")` dá `"1.234,50"`.
pub fn formata(x: Decimal, casas: i64, decimal: &str, milhar: &str) -> String {
    let texto = arredonda(x, casas).to_string();
    let (sinal, numero) = match texto.strip_prefix('-') {
        Some(resto) => ("-", resto),
        None => ("", texto.as_str()),
    };
    let (inteira, fracao) = numero.split_once('.').unwrap_or((numero, ""));
    let mut grupos = String::new();
    for (i, c) in inteira.chars().enumerate() {
        if i > 0 && (inteira.len() - i) % 3 == 0 {
            grupos.push_str(milhar);
        }
        grupos.push(c);
    }
    if fracao.is_empty() {
        format!("{sinal}{grupos}")
    } else {
        format!("{sinal}{grupos}{decimal}{fracao}")
    }
}

fn casas_validas(casas: i64) -> Result<u32, ErroDecimal> {
    if (0..=MAX_CASAS as i64).contains(&casas) {
        Ok(casas as u32)
    } else {
        Err(ErroDecimal(format!(
            "as casas de um decimal vão de 0 a {MAX_CASAS}, e foi pedido {casas}."
        )))
    }
}

impl PartialEq for Decimal {
    fn eq(&self, outro: &Decimal) -> bool {
        self.compara(outro) == Ordering::Equal
    }
}

impl Eq for Decimal {}

impl PartialOrd for Decimal {
    fn partial_cmp(&self, outro: &Decimal) -> Option<Ordering> {
        Some(self.cmp(outro))
    }
}

impl Ord for Decimal {
    fn cmp(&self, outro: &Decimal) -> Ordering {
        self.compara(outro)
    }
}

impl Default for Decimal {
    fn default() -> Decimal {
        Decimal::ZERO
    }
}

/// O texto canônico: as casas que o valor tem, `.` como separador e `-` só
/// se o valor não for zero.
impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digitos = self.m.unsigned_abs().to_string();
        let e = self.e as usize;
        let sinal = if self.m < 0 { "-" } else { "" };
        if e == 0 {
            return write!(f, "{sinal}{digitos}");
        }
        let digitos = if digitos.len() <= e {
            format!("{}{digitos}", "0".repeat(e + 1 - digitos.len()))
        } else {
            digitos
        };
        let (inteira, fracao) = digitos.split_at(digitos.len() - e);
        write!(f, "{sinal}{inteira}.{fracao}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Decimal {
        Decimal::de_texto(s).unwrap()
    }

    #[test]
    fn le_e_escreve_o_texto_canonico() {
        for s in ["0", "32.90", "-0.50", "0.001", "123456789.123456789", "-7"] {
            assert_eq!(d(s).to_string(), s);
        }
        assert_eq!(d("-0.00").to_string(), "0.00");
        for s in [
            "", "-", "1.", ".5", "1e3", "+1", "1,5", " 1", "1.2.3", "--1",
        ] {
            assert!(Decimal::de_texto(s).is_err(), "{s:?} deveria ser recusado");
        }
        assert!(Decimal::de_texto(&format!("0.{}", "1".repeat(29))).is_err());
        assert!(Decimal::de_texto(&"9".repeat(40)).is_err());
    }

    #[test]
    fn soma_subtrai_e_multiplica_sao_exatas() {
        assert_eq!(d("0.1").soma(&d("0.2")).unwrap().to_string(), "0.3");
        assert_eq!(d("32.90").multiplica(&d("3")).unwrap().to_string(), "98.70");
        assert_eq!(d("1.5").subtrai(&d("2.25")).unwrap().to_string(), "-0.75");
        assert_eq!(d("0.5").multiplica(&d("0.5")).unwrap().to_string(), "0.25");
        assert!(d(&"9".repeat(38)).soma(&d(&"9".repeat(38))).is_err());
        assert!(d(&"9".repeat(20)).multiplica(&d(&"9".repeat(20))).is_err());
    }

    #[test]
    fn a_escala_grande_demais_perde_zeros_e_depois_arredonda() {
        let a = Decimal::novo(5, 20).unwrap(); // 5e-20
        let b = Decimal::novo(5, 10).unwrap(); // 5e-10
        // 25e-30 não tem zero no fim: em 28 casas é 0,25e-28, que
        // arredonda (meio para o par) para zero.
        let p = a.multiplica(&b).unwrap();
        assert_eq!(p.casas(), MAX_CASAS);
        assert_eq!(p, Decimal::ZERO);
        let c = Decimal::novo(100, 20)
            .unwrap()
            .multiplica(&Decimal::novo(1, 10).unwrap());
        assert_eq!(c.unwrap().casas(), 28);
    }

    #[test]
    fn arredonda_meio_para_o_par() {
        let casos = [
            ("2.5", 0, "2"),
            ("3.5", 0, "4"),
            ("-2.5", 0, "-2"),
            ("-3.5", 0, "-4"),
            ("1.005", 2, "1.00"),
            ("1.015", 2, "1.02"),
            ("1.0051", 2, "1.01"),
            ("32.9", 2, "32.90"),
            ("-0.004", 2, "0.00"),
        ];
        for (x, casas, esperado) in casos {
            assert_eq!(
                d(x).arredonda(casas).unwrap().to_string(),
                esperado,
                "{x} em {casas}"
            );
        }
        assert!(d("1").arredonda(29).is_err());
        assert!(d("1").arredonda(-1).is_err());
    }

    #[test]
    fn divide_com_casas() {
        assert_eq!(d("10").divide(&d("3"), 2).unwrap().to_string(), "3.33");
        assert_eq!(d("2").divide(&d("3"), 2).unwrap().to_string(), "0.67");
        assert_eq!(d("1").divide(&d("8"), 2).unwrap().to_string(), "0.12");
        assert_eq!(d("3").divide(&d("8"), 2).unwrap().to_string(), "0.38");
        assert_eq!(d("-10").divide(&d("4"), 0).unwrap().to_string(), "-2");
        assert_eq!(d("10").divide(&d("-4"), 0).unwrap().to_string(), "-2");
        assert_eq!(d("0.30").divide(&d("0.1"), 1).unwrap().to_string(), "3.0");
        assert!(d("1").divide(&d("0.00"), 2).is_err());
    }

    #[test]
    fn igualdade_e_ordem_pelo_valor() {
        assert_eq!(d("32.9"), d("32.90"));
        assert!(d("-1.5") < d("-1.49"));
        assert!(d("0.0000000000000000000000000001") > Decimal::ZERO);
        assert!(d(&"9".repeat(38)) > d("1.5"));
        assert!(d(&format!("-{}", "9".repeat(38))) < d("-1.5"));
        assert_eq!(d("2.50").para_float(), 2.5);
    }

    #[test]
    fn formata_com_os_separadores_pedidos() {
        assert_eq!(formata(d("1234.5"), 2, ",", "."), "1.234,50");
        assert_eq!(formata(d("-1234567.891"), 2, ",", "."), "-1.234.567,89");
        assert_eq!(formata(d("999.995"), 2, ",", "."), "1.000,00");
        assert_eq!(formata(d("12"), 0, ",", "."), "12");
        assert_eq!(formata(d("0.5"), 1, ".", ""), "0.5");
        assert_eq!(para_inteiro(d("42.000")), 42);
        assert_eq!(de_texto("1,5"), None);
    }
}
