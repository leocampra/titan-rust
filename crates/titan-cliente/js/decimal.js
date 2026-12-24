// O tipo `decimal` do Titan no navegador (T146): ponto fixo exato.
//
// É o `titan_runtime::decimal` do Rust, regra por regra: o valor é m / 10^e,
// com a mantissa num BigInt que precisa caber num i128 (o que não cabe é o
// mesmo erro do Rust, nos mesmos pontos da conta) e a escala de 0 a 28.
// `+`, `-` e `*` são exatos; não há `/`, e sim `divide` com casas; o
// arredondamento é meio para o par (ABNT NBR 5891). O oráculo da T146
// confere as duas implementações caso a caso.

import { abortar } from "./nucleo.js";

export const MAX_CASAS = 28;
const MAXIMO = (1n << 127n) - 1n;
const MINIMO = -(1n << 127n);
const POT10 = Array.from({ length: 39 }, (_, i) => 10n ** BigInt(i));

function cabe(m) {
  return m >= MINIMO && m <= MAXIMO;
}

function foraDaFaixa(operacao) {
  abortar(`decimal fora da faixa em ${operacao}: o resultado passa de 38 dígitos.`);
}

/** O i128 do Rust: `m` ou o erro de `operacao`. */
function confere(m, operacao) {
  if (!cabe(m)) foraDaFaixa(operacao);
  return m;
}

/** 10^n, ou o erro de `operacao` se n passar da tabela (o `pot10` do Rust). */
function pot10(n, operacao) {
  if (n > 38) foraDaFaixa(operacao);
  return POT10[n];
}

/** n / d (d > 0) com o quociente arredondado meio para o par. */
function divideMeioPar(n, d) {
  let q = n / d;
  let r = n % d;
  if (r < 0n) {
    // A divisão euclidiana do Rust: 0 <= r < d.
    q -= 1n;
    r += d;
  }
  const outro = d - r;
  if (r < outro) return q;
  if (r > outro) return q + 1n;
  return q % 2n === 0n ? q : q + 1n;
}

/** Um valor `decimal`: m / 10^e. Imutável. */
export class Decimal {
  constructor(m, e) {
    this.m = m;
    this.e = e;
    Object.freeze(this);
  }

  /** A igualdade pelo valor que o `igual` do núcleo usa (32.9 == 32.90). */
  titan_igual(outro) {
    return outro instanceof Decimal && dec_compara(this, outro) === 0;
  }

  /** −1, 0 ou 1: a ordem que o `validacao.js` usa sem importar este módulo. */
  titan_compara(outro) {
    return dec_compara(this, outro);
  }

  /** O texto canônico, o mesmo do `Display` do Rust. */
  toString() {
    const negativo = this.m < 0n;
    let digitos = (negativo ? -this.m : this.m).toString();
    const sinal = negativo ? "-" : "";
    if (this.e === 0) return sinal + digitos;
    if (digitos.length <= this.e) digitos = "0".repeat(this.e + 1 - digitos.length) + digitos;
    const corte = digitos.length - this.e;
    return `${sinal}${digitos.slice(0, corte)}.${digitos.slice(corte)}`;
  }

  /** No JSON, a string canônica (um número JSON perderia precisão). */
  toJSON() {
    return this.toString();
  }
}

export const DECIMAL_ZERO = new Decimal(0n, 0);

/** `n` (integer) como decimal. */
export function dec_de_inteiro(n) {
  return new Decimal(BigInt(n), 0);
}

const CANONICO = /^-?[0-9]+(\.[0-9]+)?$/;

/** Lê o texto canônico; devolve a mensagem de erro em vez de abortar. */
export function dec_le(texto) {
  if (typeof texto !== "string" || !CANONICO.test(texto)) {
    return {
      erro:
        `'${texto}' não é um decimal: escreva só dígitos, com '.' antes das casas ` +
        '(por exemplo, "32.90").',
    };
  }
  const ponto = texto.indexOf(".");
  const e = ponto < 0 ? 0 : texto.length - ponto - 1;
  if (e > MAX_CASAS) {
    return { erro: `'${texto}' tem ${e} casas, e um decimal tem no máximo ${MAX_CASAS}.` };
  }
  const m = BigInt(ponto < 0 ? texto : texto.slice(0, ponto) + texto.slice(ponto + 1));
  if (!cabe(m) || m === MINIMO) {
    return { erro: "decimal fora da faixa em a leitura: o resultado passa de 38 dígitos." };
  }
  return { valor: new Decimal(m, e) };
}

/** Lê o texto canônico, ou aborta com a mensagem do Rust. */
export function dec_de_texto(texto) {
  const lido = dec_le(texto);
  if (lido.erro !== undefined) abortar(lido.erro);
  return lido.valor;
}

function naEscala(d, e, operacao) {
  return confere(d.m * pot10(e - d.e, operacao), operacao);
}

/** Escala acima de 28: tira os zeros do fim e, se preciso, arredonda. */
function limitado(m, e) {
  if (e <= MAX_CASAS) return new Decimal(m, e);
  while (e > MAX_CASAS && m % 10n === 0n) {
    m /= 10n;
    e -= 1;
  }
  if (e <= MAX_CASAS) return new Decimal(m, e);
  return new Decimal(divideMeioPar(m, POT10[e - MAX_CASAS]), MAX_CASAS);
}

export function dec_soma(a, b) {
  const e = Math.max(a.e, b.e);
  const m = naEscala(a, e, "uma soma") + naEscala(b, e, "uma soma");
  return new Decimal(confere(m, "uma soma"), e);
}

export function dec_subtrai(a, b) {
  const e = Math.max(a.e, b.e);
  const m = naEscala(a, e, "uma subtração") - naEscala(b, e, "uma subtração");
  return new Decimal(confere(m, "uma subtração"), e);
}

export function dec_multiplica(a, b) {
  return limitado(confere(a.m * b.m, "uma multiplicação"), a.e + b.e);
}

export function dec_negativo(a) {
  return new Decimal(confere(-a.m, "uma negação"), a.e);
}

function casasValidas(casas) {
  if (!(casas >= 0 && casas <= MAX_CASAS)) {
    abortar(`as casas de um decimal vão de 0 a ${MAX_CASAS}, e foi pedido ${casas}.`);
  }
  return casas;
}

/** O valor com exatamente `casas` casas, meio para o par. */
export function dec_arredonda(a, casas) {
  casasValidas(casas);
  if (casas >= a.e) return new Decimal(naEscala(a, casas, "um arredondamento"), casas);
  return new Decimal(divideMeioPar(a.m, POT10[a.e - casas]), casas);
}

/** a / b com exatamente `casas` casas, arredondado uma vez só. */
export function dec_divide(a, b, casas) {
  casasValidas(casas);
  if (b.m === 0n) abortar("divisão de decimal por zero.");
  let n = confere(a.m * pot10(b.e + casas, "uma divisão"), "uma divisão");
  let d = confere(b.m * pot10(a.e, "uma divisão"), "uma divisão");
  if (d < 0n) {
    n = confere(-n, "uma divisão");
    d = confere(-d, "uma divisão");
  }
  return new Decimal(divideMeioPar(n, d), casas);
}

/** −1, 0 ou 1, pelo valor. */
export function dec_compara(a, b) {
  const e = Math.max(a.e, b.e);
  const x = a.m * POT10[e - a.e];
  const y = b.m * POT10[e - b.e];
  return x < y ? -1 : x > y ? 1 : 0;
}

export function dec_igual(a, b) {
  return dec_compara(a, b) === 0;
}

/** O float mais próximo, o mesmo do `parse::<f64>` do Rust. */
export function dec_para_float(a) {
  return Number(a.toString());
}

// ---- a capability `decimal` (os nomes do Titan) ------------------------------

/** `decimal.arredonda(x, casas)`. */
export const arredonda = dec_arredonda;

/** `decimal.divide(a, b, casas)`. */
export const divide = dec_divide;

/** `decimal.de_texto(s)`: `nil` no que não é o texto canônico. */
export function de_texto(s) {
  const lido = dec_le(s);
  return lido.erro === undefined ? lido.valor : null;
}

/** `decimal.para_inteiro(x)`: só um valor sem fração, que caiba em integer. */
export function para_inteiro(x) {
  const p = POT10[x.e];
  if (x.m % p !== 0n) {
    abortar(
      `decimal.para_inteiro: ${x} tem fração; arredonde antes com decimal.arredonda(x, 0).`,
    );
  }
  const n = x.m / p;
  if (n > 9223372036854775807n || n < -9223372036854775808n) {
    abortar(`decimal.para_inteiro: ${x} não cabe num integer.`);
  }
  if (n > BigInt(Number.MAX_SAFE_INTEGER) || n < -BigInt(Number.MAX_SAFE_INTEGER)) {
    abortar(
      `integer fora da faixa: o resultado passa de ±${Number.MAX_SAFE_INTEGER}, o maior ` +
        "inteiro exato no JavaScript.",
    );
  }
  return Number(n);
}

/** `decimal.formata(x, casas, separador_decimal, separador_de_milhar)`. */
export function formata(x, casas, decimal, milhar) {
  const texto = dec_arredonda(x, casas).toString();
  const negativo = texto.startsWith("-");
  const numero = negativo ? texto.slice(1) : texto;
  const ponto = numero.indexOf(".");
  const inteira = ponto < 0 ? numero : numero.slice(0, ponto);
  const fracao = ponto < 0 ? "" : numero.slice(ponto + 1);
  let grupos = "";
  for (let i = 0; i < inteira.length; i++) {
    if (i > 0 && (inteira.length - i) % 3 === 0) grupos += milhar;
    grupos += inteira[i];
  }
  return (negativo ? "-" : "") + grupos + (fracao === "" ? "" : decimal + fracao);
}
