// Os casos do `titan_runtime::validacao` (T118), com as mesmas mensagens.

import assert from "node:assert/strict";
import { test } from "node:test";

import {
  aninhado,
  e_email,
  e_url,
  formato,
  maximo_float,
  maximo_inteiro,
  minimo_float,
  minimo_inteiro,
  tamanho_itens,
  tamanho_texto,
  um_de_inteiro,
  um_de_texto,
} from "../js/validacao.js";

test("validação nos limites", () => {
  let e = new Map();
  tamanho_texto(e, "a", "x", 1, 3);
  tamanho_texto(e, "b", "xyz", 1, 3);
  tamanho_texto(e, "c", "ação", 1, 4); // 4 caracteres, 6 bytes
  tamanho_texto(e, "e", "😀😀", 2, 2); // 2 caracteres, 4 unidades UTF-16
  assert.equal(e.size, 0, [...e].join("; "));
  tamanho_texto(e, "a", "", 1, 3);
  tamanho_texto(e, "b", "wxyz", 1, 3);
  tamanho_texto(e, "c", "ab", 3, 3);
  tamanho_texto(e, "d", "ab", 1, 1);
  assert.equal(e.get("a"), "deve ter entre 1 e 3 caracteres");
  assert.equal(e.get("b"), "deve ter entre 1 e 3 caracteres");
  assert.equal(e.get("c"), "deve ter exatamente 3 caracteres");
  assert.equal(e.get("d"), "deve ter exatamente 1 caractere");

  e = new Map();
  tamanho_itens(e, "itens", 0, 1, 10, "item", "itens");
  tamanho_itens(e, "m", 3, 0, 2, "entrada", "entradas");
  assert.equal(e.get("itens"), "deve ter entre 1 e 10 itens");
  assert.equal(e.get("m"), "deve ter entre 0 e 2 entradas");

  e = new Map();
  minimo_inteiro(e, "a", 0, 0);
  maximo_inteiro(e, "b", 10, 10);
  minimo_float(e, "c", 0.5, 0.5);
  assert.equal(e.size, 0);
  minimo_inteiro(e, "a", -1, 0);
  maximo_inteiro(e, "b", 11, 10);
  minimo_float(e, "c", NaN, 0);
  maximo_float(e, "d", 2.5, 2);
  maximo_float(e, "f", 1001, 1000.5);
  assert.equal(e.get("a"), "deve ser no mínimo 0");
  assert.equal(e.get("b"), "deve ser no máximo 10");
  assert.equal(e.get("c"), "deve ser no mínimo 0");
  assert.equal(e.get("d"), "deve ser no máximo 2");
  assert.equal(e.get("f"), "deve ser no máximo 1000.5");
});

test("email, url e um_de", () => {
  for (const ok of ["a@b.co", "nome.sobrenome+tag@sub.exemplo.com.br"]) {
    assert.ok(e_email(ok), ok);
  }
  for (const ruim of [
    "",
    "a",
    "a@",
    "@b.co",
    "a@b",
    "a@@b.co",
    "a b@c.co",
    "a@b..co",
    "a@-b.co",
    "a b@c.co", // espaço não separável: White_Space
  ]) {
    assert.ok(!e_email(ruim), ruim);
  }
  // U+FEFF não é White_Space no Unicode (o `\s` do JavaScript diria que é).
  assert.ok(e_email("a﻿b@c.co"));
  assert.ok(!e_email("a".repeat(250) + "@b.co"));
  for (const ok of ["https://exemplo.com", "http://localhost:3000/x?y=1"]) {
    assert.ok(e_url(ok), ok);
  }
  for (const ruim of ["exemplo.com", "ftp://x.com", "https://", "https:// x.com", "https://.x"]) {
    assert.ok(!e_url(ruim), ruim);
  }
  const e = new Map();
  um_de_texto(e, "t", "fisico", ["fisico", "digital"]);
  um_de_inteiro(e, "n", 2, [1, 2]);
  assert.equal(e.size, 0);
  um_de_texto(e, "t", "outro", ["fisico", "digital"]);
  um_de_inteiro(e, "n", 3, [1, 2]);
  assert.equal(e.get("t"), "deve ser um destes: fisico, digital");
  assert.equal(e.get("n"), "deve ser um destes: 1, 2");
});

test("a primeira falha fica, e aninhado prefixa o caminho", () => {
  const e = new Map();
  minimo_inteiro(e, "x", -1, 0);
  maximo_inteiro(e, "x", -1, -5);
  assert.equal(e.get("x"), "deve ser no mínimo 0");
  const sub = new Map();
  minimo_float(sub, "preco", -1, 0);
  aninhado(e, "itens[2]", sub);
  assert.equal(e.get("itens[2].preco"), "deve ser no mínimo 0");
});

test("formato regex casa o valor inteiro", () => {
  const e = new Map();
  formato(e, "cep", "01234-567", "[0-9]{5}-[0-9]{3}");
  assert.equal(e.size, 0);
  formato(e, "cep", "x01234-567", "[0-9]{5}-[0-9]{3}");
  assert.equal(e.get("cep"), "não está no formato esperado");
  // A alternância fica dentro da âncora: "ab|cd" não casa "abx".
  const f = new Map();
  formato(f, "s", "abx", "ab|cd");
  assert.equal(f.get("s"), "não está no formato esperado");
});
