// Os casos do `titan-texto` (Rust, tests/texto.rs), com as mesmas mensagens,
// mais os que só o JavaScript precisa: bytes UTF-8 (não unidades UTF-16),
// o BOM preservado e o i64 do `parse` do Rust.

import assert from "node:assert/strict";
import { test } from "node:test";

import { ErroTitan } from "../js/nucleo.js";
import {
  apara,
  byte,
  comeca_com,
  contem,
  de_inteiro,
  divide,
  junta,
  maiusculas,
  minusculas,
  para_inteiro,
  sem_acentos,
  sub,
  tamanho,
  termina_com,
  troca,
} from "../js/texto.js";

function falha(f) {
  assert.throws(f, ErroTitan);
  try {
    f();
  } catch (erro) {
    return erro.message;
  }
}

test("byte lê o byte no índice 1-based", () => {
  assert.equal(byte("abc", 1), 97);
  assert.equal(byte("abc", 3), 99);
  assert.equal(byte("ç", 1), 0xc3);
  assert.equal(byte("ç", 2), 0xa7);
});

test("byte fora da faixa: as mensagens do Rust", () => {
  assert.equal(falha(() => byte("abc", 0)), "índice 0 inválido: strings em Titan começam em 1");
  assert.equal(falha(() => byte("abc", -1)), "índice -1 fora da faixa (string tem 3 bytes)");
  assert.equal(falha(() => byte("abc", 4)), "índice 4 fora da faixa (string tem 3 bytes)");
});

test("sub fatia com i e j inclusivos, sobre bytes", () => {
  assert.equal(sub("hello world", 1, 5), "hello");
  assert.equal(sub("hello world", 7, 11), "world");
  assert.equal(sub("abc", 1, 99), "abc");
  assert.equal(sub("abc", 3, 1), "");
  assert.equal(sub("ação", 1, 3), "aç");
  assert.equal(sub("﻿a", 1, 3), "﻿");
});

test("sub inválido: as mensagens do Rust", () => {
  assert.equal(falha(() => sub("abc", 0, 2)), "índice 0 inválido: strings em Titan começam em 1");
  assert.equal(falha(() => sub("abc", -1, 2)), "índices negativos não são aceitos (-1, 2)");
  assert.equal(
    falha(() => sub("abc", 5, 6)),
    "índice inicial 5 fora da faixa (string tem 3 bytes)",
  );
  assert.equal(
    falha(() => sub("ação", 1, 2)),
    "texto.sub(1, 2) corta um caractere UTF-8 multi-byte ao meio",
  );
});

test("para_inteiro: o parse::<i64> do Rust sobre o texto aparado", () => {
  assert.equal(para_inteiro("42"), 42);
  assert.equal(para_inteiro("-7"), -7);
  assert.equal(para_inteiro("+7"), 7);
  assert.equal(para_inteiro("  7\n"), 7);
  for (const ruim of ["abc", "", "1.5", "1e3", "0x10", "- 1", "9223372036854775808"]) {
    assert.equal(falha(() => para_inteiro(ruim)), `'${ruim}' não é um inteiro válido`);
  }
  // Válido no Rust, além do integer exato do JavaScript (ADR 0036).
  assert.match(falha(() => para_inteiro("9223372036854775807")), /integer fora da faixa/);
});

test("de_inteiro e tamanho", () => {
  assert.equal(de_inteiro(42), "42");
  assert.equal(de_inteiro(-7), "-7");
  assert.equal(de_inteiro(0), "0");
  assert.equal(tamanho("abc"), 3);
  assert.equal(tamanho(""), 0);
  assert.equal(tamanho("á"), 2);
  assert.equal(tamanho("😀"), 4);
});

// T173: os mesmos casos de `titan-texto/tests/texto.rs`.
test("minusculas, maiusculas e apara batem com o Rust", () => {
  assert.equal(minusculas("  Ana@Exemplo.COM "), "  ana@exemplo.com ");
  assert.equal(minusculas("ΟΔΟΣ"), "οδος");
  assert.equal(minusculas("ÁÉÎÕÜÇ"), "áéîõüç");
  assert.equal(maiusculas("straße"), "STRASSE");
  assert.equal(maiusculas("ação"), "AÇÃO");
  assert.equal(apara("\u00a0\t ana \n\u2003"), "ana");
  assert.equal(apara("   "), "");
  assert.equal(apara("a b"), "a b");
});

test("contem, comeca_com e termina_com", () => {
  assert.ok(contem("padaria da esquina", "da esq") && contem("abc", ""));
  assert.ok(!contem("abc", "B"));
  assert.ok(comeca_com("abc", "ab") && !comeca_com("abc", "bc"));
  assert.ok(termina_com("abc", "bc") && !termina_com("abc", "ab"));
});

test("troca, divide e junta: os casos do Rust", () => {
  assert.equal(troca("a.b.c", ".", ", "), "a, b, c");
  assert.equal(troca("aaa", "aa", "b"), "ba");
  assert.equal(troca("abc", "", "x"), "abc");
  assert.equal(troca("a", "a", "$&"), "$&");
  assert.deepEqual(divide("a,,b,", ","), ["a", "", "b", ""]);
  assert.deepEqual(divide("", ","), [""]);
  assert.equal(falha(() => divide("abc", "")), "texto.divide precisa de um separador que não seja vazio");
  assert.equal(junta(["a", "", "b"], ", "), "a, , b");
  assert.equal(junta([], ","), "");
});

test("sem_acentos: os casos do Rust", () => {
  assert.equal(sem_acentos("São João, AÇÚCAR e pingüim"), "Sao Joao, ACUCAR e pinguim");
  assert.equal(sem_acentos("Sa\u0303o"), "Sao");
  assert.equal(sem_acentos("Łódź Århus ıİ"), "Lodz Arhus iI");
  assert.equal(sem_acentos("ß 日本 😀 Ω"), "ß 日本 😀 Ω");
});
