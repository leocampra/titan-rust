// Capability `tempo` no alvo JS (T123): o espelho do `titan-tempo`, a
// primeira com efeitos (T116). `esperar` é assíncrona e falível (no
// JavaScript, `async` que pode lançar `ErroTitan`); `duracao_ms` só falível.

import * as h from "./datas.js";
import { abortar } from "./nucleo.js";

/** `tempo.esperar(ms)`. */
export async function esperar(ms) {
  if (ms < 0) abortar(`tempo.esperar: o tempo não pode ser negativo (${ms} ms).`);
  await new Promise((pronto) => setTimeout(pronto, ms));
}

const ESPACO_NAS_PONTAS = /^\p{White_Space}+|\p{White_Space}+$/gu;
const MAXIMO_I64 = 2n ** 63n - 1n;

/** `tempo.duracao_ms(texto)`: "250ms", "2s", "5m", "1h" em milissegundos. */
export function duracao_ms(texto) {
  const erro = () =>
    abortar(
      `tempo.duracao_ms: '${texto}' não é uma duração; use um inteiro seguido de ms, s, m ou h (ex.: "250ms", "2s").`,
    );
  const t = texto.replace(ESPACO_NAS_PONTAS, "");
  let numero;
  let fator;
  if (t.endsWith("ms")) [numero, fator] = [t.slice(0, -2), 1n];
  else if (t.endsWith("s")) [numero, fator] = [t.slice(0, -1), 1000n];
  else if (t.endsWith("m")) [numero, fator] = [t.slice(0, -1), 60000n];
  else if (t.endsWith("h")) [numero, fator] = [t.slice(0, -1), 3600000n];
  else erro();
  numero = numero.replace(ESPACO_NAS_PONTAS, "");
  if (!/^[+-]?[0-9]+$/.test(numero)) erro();
  const n = BigInt(numero);
  if (n < 0n || n > MAXIMO_I64) erro();
  const ms = n * fator;
  if (ms > MAXIMO_I64) erro();
  if (ms > 9007199254740991n) {
    abortar(
      `integer fora da faixa: o resultado passa de ±9007199254740991, o maior inteiro exato no JavaScript.`,
    );
  }
  return Number(ms);
}

// ---- datas (T147) -------------------------------------------------------------
//
// O calendário é o do `datas.js` (o mesmo do Rust, conta por conta). O fuso
// só entra em `hoje`, `data_local` e `formata_local`, pelo `Intl`, como o
// `jiff` faz no Rust com o mesmo tzdb.

const FAIXA = "a data sai da faixa dos anos 1 a 9999";

function na_faixa(funcao, valor) {
  if (valor === null) abortar(`tempo.${funcao}: ${FAIXA}.`);
  return valor;
}

/** `tempo.agora()`: o instante atual, em milissegundos. */
export function agora() {
  return na_faixa("agora", h.data_hora_de_ms(Date.now()));
}

const FORMATOS = new Map();

function formato(funcao, fuso) {
  let f = FORMATOS.get(fuso);
  if (f === undefined) {
    try {
      f = new Intl.DateTimeFormat("en-US", {
        timeZone: fuso,
        hourCycle: "h23",
        era: "short",
        year: "numeric",
        month: "numeric",
        day: "numeric",
        hour: "numeric",
        minute: "numeric",
        second: "numeric",
      });
    } catch {
      abortar(`tempo.${funcao}: '${fuso}' não é um fuso conhecido; use um nome IANA, como "America/Sao_Paulo".`);
    }
    FORMATOS.set(fuso, f);
  }
  return f;
}

/** `[dias, hora, minuto, segundo]` do instante `t` no fuso. */
function local(funcao, t, fuso) {
  const partes = {};
  for (const p of formato(funcao, fuso).formatToParts(new Date(t))) partes[p.type] = p.value;
  // O ano 0 do calendário é o "1 BC" do `Intl`.
  const ano = partes.era === "BC" ? 1 - Number(partes.year) : Number(partes.year);
  const dias = na_faixa(funcao, h.data_nova(ano, Number(partes.month), Number(partes.day)));
  return [dias, Number(partes.hour), Number(partes.minute), Number(partes.second)];
}

/** `tempo.hoje(fuso)`: a data de agora no fuso. */
export function hoje(fuso) {
  return local("hoje", Date.now(), fuso)[0];
}

/** `tempo.data(ano, mes, dia)`: aborta se a data não existe. */
export function data(ano, mes, dia) {
  const d = h.data_nova(ano, mes, dia);
  if (d === null) abortar(`tempo.data: ${ano}-${mes}-${dia} não é uma data entre os anos 1 e 9999.`);
  return d;
}

export const data_de_texto = h.data_de_texto;
export const data_hora_de_texto = h.data_hora_de_texto;

export function ano(d) {
  return h.civil_de_dias(d)[0];
}

export function mes(d) {
  return h.civil_de_dias(d)[1];
}

export function dia(d) {
  return h.civil_de_dias(d)[2];
}

export const dia_da_semana = h.dia_da_semana;

export function soma_dias(d, n) {
  return na_faixa("soma_dias", h.data_soma_dias(d, n));
}

export function soma_meses(d, n) {
  return na_faixa("soma_meses", h.data_soma_meses(d, n));
}

export function dias_entre(a, b) {
  return b - a;
}

export const inicio_do_mes = h.data_inicio_do_mes;
export const formata = h.data_formata;

/** `tempo.data_local(t, fuso)`: a data do instante no fuso. */
export function data_local(t, fuso) {
  return local("data_local", t, fuso)[0];
}

/** `tempo.formata_local(t, fuso, molde)`: `aaaa mm dd hh mi ss` no fuso. */
export function formata_local(t, fuso, molde) {
  const [dias, hora, minuto, segundo] = local("formata_local", t, fuso);
  const [a, m, d] = h.civil_de_dias(dias);
  const dois = (n) => String(n).padStart(2, "0");
  return h.substitui(molde, [
    ["aaaa", String(a).padStart(4, "0")],
    ["mm", dois(m)],
    ["dd", dois(d)],
    ["hh", dois(hora)],
    ["mi", dois(minuto)],
    ["ss", dois(segundo)],
  ]);
}

export function soma_segundos(t, n) {
  return na_faixa("soma_segundos", h.data_hora_soma_segundos(t, n));
}

/** Os segundos inteiros de `a` até `b`, cortando a fração (como o Rust). */
export function segundos_entre(a, b) {
  return Math.trunc((b - a) / 1000);
}
