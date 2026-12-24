// `le_props` (T142) dá os mesmos valores que o `json.js`, para o JSON que o
// servidor escreve; o que foge da forma é erro.

import assert from "node:assert/strict";
import { test } from "node:test";

import { codifica, decodifica } from "../js/json.js";
import { le_props } from "../js/props.js";

class Ponto {
  constructor(c) {
    this.x = c.x;
    this.y = c.y;
  }
  static $json = { nome: "Ponto", campos: [["x", "x", "integer", null], ["y", "y", "float", null]] };
}

class Forma {
  constructor(variante, campos) {
    this.variante = variante;
    this.campos = campos;
  }
  static $json = { nome: "Forma", variantes: [["Vazia", []], ["Circulo", ["float"]], ["Ret", ["float", "float"]]] };
}

class Caixa {
  constructor(c) {
    Object.assign(this, c);
  }
  static $json = {
    nome: "Caixa",
    campos: [
      ["nome", "nome", "string", null],
      ["tipo", "tipo_", "string", null],
      ["tags", "tags", ["array", "string"], null],
      ["por_id", "por_id", ["map", "integer", ["record", () => Ponto]], null],
      ["por_nome", "por_nome", ["map", "string", "boolean"], null],
      ["formas", "formas", ["array", ["enum", () => Forma]], null],
      ["talvez", "talvez", ["opcional", "string"], null],
      ["n", "n", "integer", () => 7],
      ["nada", "nada", "nil", null],
    ],
  };
}

const CAIXA = ["record", () => Caixa];

const exemplo = () =>
  new Caixa({
    nome: "a \"b\" <c>",
    tipo_: "t",
    tags: ["x", "y"],
    por_id: new Map([[3, new Ponto({ x: -1, y: 2.5 })], [10, new Ponto({ x: 0, y: 1e-7 })]]),
    por_nome: new Map([["ok", true]]),
    formas: [new Forma("Vazia", []), new Forma("Circulo", [1.5]), new Forma("Ret", [2.0, 3.0])],
    talvez: null,
    n: 4,
    nada: null,
  });

test("le_props dá o mesmo valor que o decodifica do json.js", () => {
  const texto = codifica(CAIXA, exemplo());
  const lido = le_props(CAIXA, JSON.parse(texto));
  assert.deepStrictEqual(lido, decodifica(CAIXA, texto));
  assert.deepStrictEqual(lido, exemplo());
  assert.ok(lido.por_id.get(3) instanceof Ponto);
});

test("campo com padrao e opcional ausentes, como no Rust", () => {
  const texto = '{"nome":"n","tipo":"t","tags":[],"por_id":{},"por_nome":{},"formas":[],"nada":null}';
  const lido = le_props(CAIXA, JSON.parse(texto));
  assert.deepStrictEqual(lido, decodifica(CAIXA, texto));
  assert.equal(lido.n, 7);
  assert.equal(lido.talvez, null);
});

test("o que foge da forma é erro, com o caminho", () => {
  const base = JSON.parse(codifica(CAIXA, exemplo()));
  const casos = [
    [{ ...base, n: 1.5 }, /integer em n/],
    [{ ...base, n: 2 ** 53 }, /integer em n/],
    [{ ...base, tags: ["a", 1] }, /string em tags\[1\]/],
    [{ ...base, por_id: { x: base.por_id["3"] } }, /chave integer/],
    [{ ...base, formas: [{ tipo: "Triangulo" }] }, /Forma em formas\[0\]/],
    [{ ...base, formas: [{ tipo: "Ret", dados: [1] }] }, /2 dados/],
    [(({ nome, ...resto }) => resto)(base), /o campo nome/],
    [[], /Caixa em \(raiz\)/],
  ];
  for (const [valor, msg] of casos) {
    assert.throws(() => le_props(CAIXA, valor), msg);
  }
});
