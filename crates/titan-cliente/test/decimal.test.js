// O `decimal` do navegador (T146) com os mesmos casos dos testes do
// `titan_runtime::decimal`; o oráculo confere as duas implementações em
// massa.

import assert from "node:assert/strict";
import { test } from "node:test";

import {
  Decimal,
  DECIMAL_ZERO,
  MAX_CASAS,
  dec_arredonda,
  dec_compara,
  dec_de_texto,
  dec_divide,
  dec_igual,
  dec_le,
  dec_multiplica,
  dec_para_float,
  dec_soma,
  dec_subtrai,
  de_texto,
  formata,
  para_inteiro,
} from "../js/decimal.js";
import { ErroTitan, clonar, igual } from "../js/nucleo.js";

const d = dec_de_texto;

test("lê e escreve o texto canônico", () => {
  for (const s of ["0", "32.90", "-0.50", "0.001", "123456789.123456789", "-7"]) {
    assert.equal(d(s).toString(), s);
  }
  assert.equal(d("-0.00").toString(), "0.00");
  for (const s of ["", "-", "1.", ".5", "1e3", "+1", "1,5", " 1", "1.2.3", "--1"]) {
    assert.ok(dec_le(s).erro, `${JSON.stringify(s)} deveria ser recusado`);
  }
  assert.ok(dec_le(`0.${"1".repeat(29)}`).erro);
  assert.ok(dec_le("9".repeat(40)).erro);
  assert.ok(dec_le(`-${(1n << 127n).toString()}`).erro);
  assert.equal(dec_le(`-${((1n << 127n) - 1n).toString()}`).valor.m, -((1n << 127n) - 1n));
  assert.equal(JSON.stringify({ preco: d("32.90") }), '{"preco":"32.90"}');
});

test("soma, subtrai e multiplica são exatas", () => {
  assert.equal(dec_soma(d("0.1"), d("0.2")).toString(), "0.3");
  assert.equal(dec_multiplica(d("32.90"), d("3")).toString(), "98.70");
  assert.equal(dec_subtrai(d("1.5"), d("2.25")).toString(), "-0.75");
  assert.equal(dec_multiplica(d("0.5"), d("0.5")).toString(), "0.25");
  assert.throws(() => dec_soma(d("9".repeat(38)), d("9".repeat(38))), ErroTitan);
  assert.throws(() => dec_multiplica(d("9".repeat(20)), d("9".repeat(20))), ErroTitan);
});

test("a escala grande demais perde zeros e depois arredonda", () => {
  const p = dec_multiplica(new Decimal(5n, 20), new Decimal(5n, 10));
  assert.equal(p.e, MAX_CASAS);
  assert.ok(dec_igual(p, DECIMAL_ZERO));
  assert.equal(dec_multiplica(new Decimal(100n, 20), new Decimal(1n, 10)).e, 28);
});

test("arredonda meio para o par", () => {
  const casos = [
    ["2.5", 0, "2"],
    ["3.5", 0, "4"],
    ["-2.5", 0, "-2"],
    ["-3.5", 0, "-4"],
    ["1.005", 2, "1.00"],
    ["1.015", 2, "1.02"],
    ["1.0051", 2, "1.01"],
    ["32.9", 2, "32.90"],
    ["-0.004", 2, "0.00"],
  ];
  for (const [x, casas, esperado] of casos) {
    assert.equal(dec_arredonda(d(x), casas).toString(), esperado, `${x} em ${casas}`);
  }
  assert.throws(() => dec_arredonda(d("1"), 29), ErroTitan);
  assert.throws(() => dec_arredonda(d("1"), -1), ErroTitan);
});

test("divide com casas", () => {
  const casos = [
    ["10", "3", 2, "3.33"],
    ["2", "3", 2, "0.67"],
    ["1", "8", 2, "0.12"],
    ["3", "8", 2, "0.38"],
    ["-10", "4", 0, "-2"],
    ["10", "-4", 0, "-2"],
    ["0.30", "0.1", 1, "3.0"],
  ];
  for (const [a, b, casas, esperado] of casos) {
    assert.equal(dec_divide(d(a), d(b), casas).toString(), esperado, `${a} / ${b}`);
  }
  assert.throws(() => dec_divide(d("1"), d("0.00"), 2), /por zero/);
});

test("formata com os separadores pedidos", () => {
  assert.equal(formata(d("1234.5"), 2, ",", "."), "1.234,50");
  assert.equal(formata(d("-1234567.891"), 2, ",", "."), "-1.234.567,89");
  assert.equal(formata(d("999.995"), 2, ",", "."), "1.000,00");
  assert.equal(formata(d("12"), 0, ",", "."), "12");
  assert.equal(formata(d("0.5"), 1, ".", ""), "0.5");
  assert.equal(para_inteiro(d("42.000")), 42);
  assert.throws(() => para_inteiro(d("4.5")), /tem fração/);
  assert.equal(de_texto("1,5"), null);
});

test("igualdade e ordem pelo valor, também dentro de compostos", () => {
  assert.ok(dec_igual(d("32.9"), d("32.90")));
  assert.equal(dec_compara(d("-1.5"), d("-1.49")), -1);
  assert.equal(dec_compara(d("0.0000000000000000000000000001"), DECIMAL_ZERO), 1);
  assert.equal(dec_para_float(d("2.50")), 2.5);
  assert.ok(igual([d("1.5")], [d("1.50")]));
  assert.ok(!igual([d("1.5")], [d("1.51")]));
  const c = clonar({ preco: d("3.10") });
  assert.ok(c.preco instanceof Decimal);
  assert.equal(c.preco.toString(), "3.10");
});
