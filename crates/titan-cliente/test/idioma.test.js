import { test } from "node:test";
import assert from "node:assert/strict";

import { define_idioma as define, idioma as atual, traduz as t } from "../js/nucleo.js";
import * as formata from "../js/formata.js";
import { dec_de_texto } from "../js/decimal.js";
import { data_de_texto, data_hora_de_texto } from "../js/datas.js";

const IDIOMAS = ["pt-BR", "pt-PT", "en", "en-US", "en-GB", "es", "es-MX", "es-AR", "fr", "de", "it"];

test("t escolhe a mensagem do idioma, e a primeira quando não a tem", () => {
  const m = { "pt-BR": (a) => `Olá, ${a}`, en: (a) => `Hello, ${a}` };
  define("en");
  assert.equal(atual(), "en");
  assert.equal(t(m, "Ana"), "Hello, Ana");
  define("fr");
  assert.equal(t(m, "Ana"), "Olá, Ana");
  define("toString");
  assert.equal(t(m, "Ana"), "Olá, Ana");
  define(undefined);
  assert.equal(atual(), "toString", "sem idioma, fica o de antes");
  define("pt-BR");
});

// A tabela é nossa, mas quem sabe como se escreve em cada idioma é o CLDR,
// que o Node traz no `Intl`.
test("números e datas como o Intl", () => {
  for (const idioma of IDIOMAS) {
    define(idioma);
    for (const texto of ["0", "7.5", "999.99", "1234.5", "12345.67", "-1234567.89"]) {
      const intl = new Intl.NumberFormat(idioma, { minimumFractionDigits: 2, maximumFractionDigits: 2 });
      assert.equal(formata.numero(dec_de_texto(texto), 2), intl.format(Number(texto)), `${idioma} ${texto}`);
    }
    for (const n of [0, 12, 1234, 123456, -9876543]) {
      assert.equal(formata.inteiro(n), new Intl.NumberFormat(idioma).format(n), `${idioma} ${n}`);
    }
    const dia = new Intl.DateTimeFormat(idioma, {
      day: "2-digit",
      month: "2-digit",
      year: "numeric",
      timeZone: "UTC",
    });
    assert.equal(formata.data(data_de_texto("2026-02-03")), dia.format(new Date("2026-02-03T00:00:00Z")), idioma);
  }
  define("pt-BR");
});

test("dinheiro como o Intl, com o R$ em todo idioma", () => {
  for (const idioma of IDIOMAS) {
    define(idioma);
    for (const moeda of ["BRL", "USD", "EUR", "GBP", "MXN", "ARS", "CHF", "JPY"]) {
      // Sem empates: o `decimal` arredonda meio para o par, e o `Intl`, não.
      for (const texto of ["0.4", "1234.6", "-1234567.89"]) {
        const nosso = formata.moeda(dec_de_texto(texto), moeda);
        // Os códigos no lugar do símbolo variam: das moedas sem símbolo na
        // tabela, vale o número e o sinal.
        const intl = new Intl.NumberFormat(idioma, { style: "currency", currency: moeda }).format(Number(texto));
        const limpo = (s) => s.replace(/[^\d.,-]/g, "");
        assert.equal(limpo(nosso), limpo(intl), `${idioma} ${moeda} ${texto}`);
        if (["USD", "EUR", "GBP"].includes(moeda) && !(idioma === "es-MX")) {
          assert.equal(nosso, intl, `${idioma} ${moeda} ${texto}`);
        }
        if (moeda === "BRL") assert.ok(nosso.includes("R$"), nosso);
      }
    }
  }
  define("pt-BR");
});

test("a hora no fuso, de 24 e de 12 horas", () => {
  const t = data_hora_de_texto("2026-02-03T15:04:00Z");
  define("pt-BR");
  assert.equal(formata.data_hora(t, "America/Sao_Paulo"), "03/02/2026 12:04");
  define("en");
  assert.equal(formata.data_hora(t, "America/Sao_Paulo"), "02/03/2026, 12:04 PM");
  assert.equal(formata.data_hora(t, "Asia/Tokyo"), "02/04/2026, 12:04 AM");
  define("pt-BR");
  assert.throws(() => formata.moeda(dec_de_texto("1"), "real"), /não é o código de uma moeda/);
});
