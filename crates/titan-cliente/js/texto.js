// Capability `texto` no alvo JS (T123): o espelho do `titan-texto`. Opera
// sobre os **bytes UTF-8** da string, como o Rust — o JavaScript guarda
// UTF-16, então cada função converte (com um cache de uma entrada, porque o
// uso típico é percorrer a mesma string byte a byte).

import { abortar, inteiro, string_len } from "./nucleo.js";

const codificador = new TextEncoder();
const decodificador = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

let ultimaString = null;
let ultimosBytes = null;

function bytes(s) {
  if (s !== ultimaString) {
    ultimaString = s;
    ultimosBytes = codificador.encode(s);
  }
  return ultimosBytes;
}

const INDICE_ZERO = "índice 0 inválido: strings em Titan começam em 1";

/** `texto.byte(s, i)`: o i-ésimo byte (1-based). */
export function byte(s, i) {
  if (i === 0) abortar(INDICE_ZERO);
  const b = bytes(s);
  if (i < 0 || i > b.length) abortar(`índice ${i} fora da faixa (string tem ${b.length} bytes)`);
  return b[i - 1];
}

/** `texto.sub(s, i, j)`: os bytes de i a j (inclusive), como texto. */
export function sub(s, i, j) {
  if (i === 0 || j === 0) abortar(INDICE_ZERO);
  if (i < 0 || j < 0) abortar(`índices negativos não são aceitos (${i}, ${j})`);
  const b = bytes(s);
  if (i > b.length) abortar(`índice inicial ${i} fora da faixa (string tem ${b.length} bytes)`);
  if (j < i) return "";
  const fim = Math.min(j, b.length);
  try {
    return decodificador.decode(b.subarray(i - 1, fim));
  } catch {
    abortar(`texto.sub(${i}, ${j}) corta um caractere UTF-8 multi-byte ao meio`);
  }
}

const ESPACO_NAS_PONTAS = /^\p{White_Space}+|\p{White_Space}+$/gu;
const MAXIMO_I64 = 2n ** 63n - 1n;

/**
 * `texto.para_inteiro(s)`: o `parse::<i64>` do Rust sobre o texto sem os
 * espaços das pontas (sinal opcional, só dígitos ASCII).
 */
export function para_inteiro(s) {
  const t = s.replace(ESPACO_NAS_PONTAS, "");
  if (!/^[+-]?[0-9]+$/.test(t)) abortar(`'${s}' não é um inteiro válido`);
  const n = BigInt(t);
  if (n > MAXIMO_I64 || n < -MAXIMO_I64 - 1n) abortar(`'${s}' não é um inteiro válido`);
  // Cabe no i64 mas não no Number exato: `inteiro` para o programa.
  return inteiro(Number(n));
}

/** `texto.de_inteiro(n)`. */
export function de_inteiro(n) {
  return String(n);
}

/** `texto.tamanho(s)`: em bytes UTF-8. */
export function tamanho(s) {
  return string_len(s);
}

/** `texto.minusculas(s)` (T173): o `to_lowercase` do Rust, sem idioma. */
export function minusculas(s) {
  return s.toLowerCase();
}

/** `texto.maiusculas(s)` (T173): o `to_uppercase` do Rust. */
export function maiusculas(s) {
  return s.toUpperCase();
}

/** `texto.apara(s)` (T173): o `trim` do Rust (o `White_Space` do Unicode). */
export function apara(s) {
  return s.replace(ESPACO_NAS_PONTAS, "");
}

/** `texto.contem(s, parte)` (T198). */
export function contem(s, parte) {
  return s.includes(parte);
}

/** `texto.comeca_com(s, parte)` (T198). */
export function comeca_com(s, parte) {
  return s.startsWith(parte);
}

/** `texto.termina_com(s, parte)` (T198). */
export function termina_com(s, parte) {
  return s.endsWith(parte);
}

/**
 * `texto.troca(s, de, por)` (T198). Não usa o `replaceAll`, que lê `$&` e
 * `$1` no texto novo.
 */
export function troca(s, de, por) {
  return de === "" ? s : s.split(de).join(por);
}

/** `texto.divide(s, separador)` (T198). */
export function divide(s, separador) {
  if (separador === "") abortar("texto.divide precisa de um separador que não seja vazio");
  return s.split(separador);
}

/** `texto.junta(partes, separador)` (T198). */
export function junta(partes, separador) {
  return partes.join(separador);
}

// A tabela do `titan-texto`, igual letra por letra (o teste de lá compara).
const SEM_ACENTO = new Map(
  [
    ["a", "áàâãäåāăą"],
    ["A", "ÁÀÂÃÄÅĀĂĄ"],
    ["c", "çćĉċč"],
    ["C", "ÇĆĈĊČ"],
    ["d", "ďđ"],
    ["D", "ĎĐ"],
    ["e", "éèêëēĕėęě"],
    ["E", "ÉÈÊËĒĔĖĘĚ"],
    ["g", "ĝğġģ"],
    ["G", "ĜĞĠĢ"],
    ["h", "ĥħ"],
    ["H", "ĤĦ"],
    ["i", "íìîïĩīĭįı"],
    ["I", "ÍÌÎÏĨĪĬĮİ"],
    ["j", "ĵ"],
    ["J", "Ĵ"],
    ["k", "ķ"],
    ["K", "Ķ"],
    ["l", "ĺļľł"],
    ["L", "ĹĻĽŁ"],
    ["n", "ñńņň"],
    ["N", "ÑŃŅŇ"],
    ["o", "óòôõöøōŏő"],
    ["O", "ÓÒÔÕÖØŌŎŐ"],
    ["r", "ŕŗř"],
    ["R", "ŔŖŘ"],
    ["s", "śŝşšș"],
    ["S", "ŚŜŞŠȘ"],
    ["t", "ţťț"],
    ["T", "ŢŤȚ"],
    ["u", "úùûüũūŭůűų"],
    ["U", "ÚÙÛÜŨŪŬŮŰŲ"],
    ["w", "ŵ"],
    ["W", "Ŵ"],
    ["y", "ýÿŷ"],
    ["Y", "ÝŸŶ"],
    ["z", "źżž"],
    ["Z", "ŹŻŽ"],
  ].flatMap(([letra, variantes]) => [...variantes].map((v) => [v, letra])),
);

/** `texto.sem_acentos(s)` (T198): "São João" vira "Sao Joao". */
export function sem_acentos(s) {
  return s.replace(/[\u0300-\u036f]/g, "").replace(/[\u0080-\uffff]/g, (c) => SEM_ACENTO.get(c) ?? c);
}
