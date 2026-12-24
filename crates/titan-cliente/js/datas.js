// Os tipos `data` e `data_hora` do Titan no navegador (T147).
//
// O mesmo calendário do `titan_runtime::datas` do Rust, conta por conta:
// `data` é o número de dias desde 1970-01-01 e `data_hora` o de milissegundos
// desde 1970-01-01T00:00:00Z, os dois um Number comum (o maior, 9999-12-31 em
// milissegundos, cabe com folga no inteiro exato do JS). Nada aqui usa `Date`:
// o resultado não depende do fuso nem da implementação do navegador.

export const DIA_MINIMO = -719162;
export const DIA_MAXIMO = 2932896;
const MS_POR_DIA = 86400000;
export const MS_MINIMO = DIA_MINIMO * MS_POR_DIA;
export const MS_MAXIMO = (DIA_MAXIMO + 1) * MS_POR_DIA - 1;

const div = (a, b) => Math.trunc(a / b);
const mod = (a, b) => ((a % b) + b) % b;

/** Dias desde 1970-01-01 da data `ano-mes-dia` (já conferida). */
export function dias_de_civil(ano, mes, dia) {
  const y = mes <= 2 ? ano - 1 : ano;
  const era = div(y >= 0 ? y : y - 399, 400);
  const yoe = y - era * 400;
  const mp = mes > 2 ? mes - 3 : mes + 9;
  const doy = div(153 * mp + 2, 5) + dia - 1;
  const doe = yoe * 365 + div(yoe, 4) - div(yoe, 100) + doy;
  return era * 146097 + doe - 719468;
}

/** `[ano, mes, dia]` de um número de dias desde 1970-01-01. */
export function civil_de_dias(dias) {
  const z = dias + 719468;
  const era = div(z >= 0 ? z : z - 146096, 146097);
  const doe = z - era * 146097;
  const yoe = div(doe - div(doe, 1460) + div(doe, 36524) - div(doe, 146096), 365);
  const y = yoe + era * 400;
  const doy = doe - (365 * yoe + div(yoe, 4) - div(yoe, 100));
  const mp = div(5 * doy + 2, 153);
  const d = doy - div(153 * mp + 2, 5) + 1;
  const m = mp < 10 ? mp + 3 : mp - 9;
  return [m <= 2 ? y + 1 : y, m, d];
}

export function bissexto(ano) {
  return ano % 4 === 0 && (ano % 100 !== 0 || ano % 400 === 0);
}

export function dias_no_mes(ano, mes) {
  if (mes === 2) return bissexto(ano) ? 29 : 28;
  return mes === 4 || mes === 6 || mes === 9 || mes === 11 ? 30 : 31;
}

function valida(ano, mes, dia) {
  return ano >= 1 && ano <= 9999 && mes >= 1 && mes <= 12 && dia >= 1 && dia <= dias_no_mes(ano, mes);
}

/** A data `ano-mes-dia`, ou `null` se não existe entre os anos 1 e 9999. */
export function data_nova(ano, mes, dia) {
  return valida(ano, mes, dia) ? dias_de_civil(ano, mes, dia) : null;
}

/** A data a `dias` de 1970-01-01, ou `null` fora da faixa. */
export function data_de_dias(dias) {
  return dias >= DIA_MINIMO && dias <= DIA_MAXIMO ? dias : null;
}

/** Dia da semana ISO: 1 é segunda, 7 é domingo. */
export function dia_da_semana(d) {
  return mod(d + 3, 7) + 1;
}

const DIGITOS = /^[0-9]+$/;
const numero = (s) => (DIGITOS.test(s) ? Number(s) : null);

/** Lê `AAAA-MM-DD`, ou `null`. */
export function data_de_texto(texto) {
  if (typeof texto !== "string" || texto.length !== 10 || texto[4] !== "-" || texto[7] !== "-") {
    return null;
  }
  const a = numero(texto.slice(0, 4));
  const m = numero(texto.slice(5, 7));
  const d = numero(texto.slice(8, 10));
  return a === null || m === null || d === null ? null : data_nova(a, m, d);
}

const dois = (n) => String(n).padStart(2, "0");

/** `AAAA-MM-DD`. */
export function data_texto(d) {
  const [a, m, dia] = civil_de_dias(d);
  return `${String(a).padStart(4, "0")}-${dois(m)}-${dois(dia)}`;
}

/** A data com `n` dias a mais, ou `null` fora da faixa. */
export function data_soma_dias(d, n) {
  return data_de_dias(d + n);
}

/** A data com `n` meses a mais; o dia que não existe vira o último do mês. */
export function data_soma_meses(d, n) {
  const [a, m, dia] = civil_de_dias(d);
  const total = a * 12 + (m - 1) + n;
  const ano = Math.floor(total / 12);
  const mes = mod(total, 12) + 1;
  if (ano < 1 || ano > 9999) return null;
  return data_nova(ano, mes, Math.min(dia, dias_no_mes(ano, mes)));
}

export function data_inicio_do_mes(d) {
  const [a, m] = civil_de_dias(d);
  return dias_de_civil(a, m, 1);
}

/** Troca as marcas do molde, da esquerda para a direita (o `substitui` do Rust). */
export function substitui(molde, marcas) {
  let saida = "";
  let i = 0;
  fora: while (i < molde.length) {
    for (const [marca, valor] of marcas) {
      if (molde.startsWith(marca, i)) {
        saida += valor;
        i += marca.length;
        continue fora;
      }
    }
    const c = String.fromCodePoint(molde.codePointAt(i));
    saida += c;
    i += c.length;
  }
  return saida;
}

/** `aaaa`, `mm` e `dd` trocados pelo ano, mês e dia. */
export function data_formata(d, molde) {
  const [a, m, dia] = civil_de_dias(d);
  return substitui(molde, [
    ["aaaa", String(a).padStart(4, "0")],
    ["mm", dois(m)],
    ["dd", dois(dia)],
  ]);
}

// ---- data_hora ---------------------------------------------------------------

export function data_hora_de_ms(ms) {
  return ms >= MS_MINIMO && ms <= MS_MAXIMO ? ms : null;
}

/** A data em UTC. */
export function data_utc(t) {
  return Math.floor(t / MS_POR_DIA);
}

/** `[hora, minuto, segundo, milissegundo]` em UTC. */
export function hora_utc(t) {
  const ms = mod(t, MS_POR_DIA);
  return [div(ms, 3600000), div(ms, 60000) % 60, div(ms, 1000) % 60, ms % 1000];
}

export function data_hora_soma_segundos(t, n) {
  return data_hora_de_ms(t + n * 1000);
}

/** O RFC 3339, com as mesmas regras do Rust; `null` no que não for. */
export function data_hora_de_texto(texto) {
  if (typeof texto !== "string" || texto.length < 20) return null;
  const sep = texto[10];
  if ((sep !== "T" && sep !== "t" && sep !== " ") || texto[13] !== ":" || texto[16] !== ":") {
    return null;
  }
  const data = data_de_texto(texto.slice(0, 10));
  const h = numero(texto.slice(11, 13));
  const mi = numero(texto.slice(14, 16));
  const s = numero(texto.slice(17, 19));
  if (data === null || h === null || mi === null || s === null || h > 23 || mi > 59 || s > 59) {
    return null;
  }
  let resto = texto.slice(19);
  let ms = 0;
  if (resto.startsWith(".")) {
    const fracao = resto.slice(1);
    let n = 0;
    while (n < fracao.length && fracao[n] >= "0" && fracao[n] <= "9") n++;
    if (n === 0 || n > 9) return null;
    ms = Number(fracao.slice(0, Math.min(n, 3)).padEnd(3, "0"));
    resto = fracao.slice(n);
  }
  let deslocamento;
  if (resto === "Z" || resto === "z") {
    deslocamento = 0;
  } else {
    if (resto.length !== 6 || (resto[0] !== "+" && resto[0] !== "-") || resto[3] !== ":") return null;
    const oh = numero(resto.slice(1, 3));
    const om = numero(resto.slice(4, 6));
    if (oh === null || om === null || oh > 23 || om > 59) return null;
    deslocamento = (resto[0] === "-" ? -1 : 1) * (oh * 60 + om);
  }
  const local = data * MS_POR_DIA + ((h * 60 + mi) * 60 + s) * 1000 + ms;
  return data_hora_de_ms(local - deslocamento * 60000);
}

/** `AAAA-MM-DDTHH:MM:SS.mmmZ`. */
export function data_hora_texto(t) {
  const [h, mi, s, ms] = hora_utc(t);
  return `${data_texto(data_utc(t))}T${dois(h)}:${dois(mi)}:${dois(s)}.${String(ms).padStart(3, "0")}Z`;
}

// ---- leitores do JSON (o descritor de tipo os carrega, como no decimal) ----

export function data_le(texto) {
  const d = data_de_texto(texto);
  return d === null ? { erro: "" } : { valor: d };
}

export function data_hora_le(texto) {
  const t = data_hora_de_texto(texto);
  return t === null ? { erro: "" } : { valor: t };
}
