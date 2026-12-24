// T147: os mesmos casos de `titan_runtime::datas` (Rust), mais a capability
// `tempo` e o JSON. O oráculo da integração compara os dois alvos em volume.

import assert from "node:assert/strict";
import { test } from "node:test";

import * as h from "../js/datas.js";
import * as tempo from "../js/tempo.js";
import { codifica, decodifica } from "../js/json.js";
import { ErroTitan } from "../js/nucleo.js";
import { le_props } from "../js/props.js";

test("ida e volta do calendário em toda a faixa", () => {
  assert.equal(h.dias_de_civil(1970, 1, 1), 0);
  assert.equal(h.dias_de_civil(1, 1, 1), h.DIA_MINIMO);
  assert.equal(h.dias_de_civil(9999, 12, 31), h.DIA_MAXIMO);
  for (let z = h.DIA_MINIMO; z <= h.DIA_MAXIMO; z += 97) {
    const [a, m, d] = h.civil_de_dias(z);
    assert.ok(h.data_nova(a, m, d) !== null, `${z}: ${a}-${m}-${d}`);
    assert.equal(h.dias_de_civil(a, m, d), z);
  }
});

test("datas válidas, texto e dia da semana", () => {
  assert.equal(h.data_texto(h.data_nova(2024, 2, 29)), "2024-02-29");
  assert.equal(h.data_nova(2023, 2, 29), null);
  assert.equal(h.data_nova(1900, 2, 29), null);
  assert.notEqual(h.data_nova(2000, 2, 29), null);
  assert.equal(h.data_nova(0, 1, 1), null);
  assert.equal(h.data_nova(10000, 1, 1), null);
  assert.equal(h.data_de_texto("1969-12-31"), -1);
  for (const ruim of ["2026-1-01", "2026-13-01", "26-01-01", "2026/01/01", "2026-01-32", "+026-01-01"]) {
    assert.equal(h.data_de_texto(ruim), null, ruim);
  }
  assert.equal(h.dia_da_semana(h.data_nova(2026, 12, 11)), 5);
  assert.equal(h.dia_da_semana(h.data_nova(1970, 1, 1)), 4);
  assert.equal(h.dia_da_semana(h.data_nova(1969, 12, 28)), 7);
});

test("contas de data", () => {
  const d = h.data_nova(2024, 1, 31);
  assert.equal(h.data_texto(h.data_soma_meses(d, 1)), "2024-02-29");
  assert.equal(h.data_texto(h.data_soma_meses(d, 13)), "2025-02-28");
  assert.equal(h.data_texto(h.data_soma_meses(d, -2)), "2023-11-30");
  assert.equal(h.data_texto(h.data_soma_dias(d, 366)), "2025-01-31");
  assert.equal(h.data_texto(h.data_inicio_do_mes(d)), "2024-01-01");
  assert.equal(h.data_formata(d, "dd/mm/aaaa"), "31/01/2024");
  assert.equal(h.data_soma_dias(h.data_nova(9999, 12, 31), 1), null);
});

test("data_hora em texto e de volta", () => {
  assert.equal(h.data_hora_texto(h.data_hora_de_texto("2026-12-11T13:45:00.1234Z")), "2026-12-11T13:45:00.123Z");
  assert.equal(h.data_hora_texto(h.data_hora_de_texto("2026-12-11T10:45:00-03:00")), "2026-12-11T13:45:00.000Z");
  const t = h.data_hora_de_texto("1969-12-31T23:59:59.999Z");
  assert.equal(t, -1);
  assert.equal(h.data_texto(h.data_utc(t)), "1969-12-31");
  for (const ruim of [
    "2026-12-11T13:45:00",
    "2026-12-11T24:00:00Z",
    "2026-12-11T13:45:00.Z",
    "2026-12-11T13:45:00+0300",
    "2026-12-11X13:45:00Z",
  ]) {
    assert.equal(h.data_hora_de_texto(ruim), null, ruim);
  }
  assert.equal(h.data_hora_de_texto("0001-01-01T00:00:00+00:01"), null);
});

test("a capability tempo: fuso, formatação e os abortos", () => {
  const t = tempo.data_hora_de_texto("2026-12-11T01:30:00Z");
  assert.equal(h.data_texto(tempo.data_local(t, "America/Sao_Paulo")), "2026-12-10");
  assert.equal(h.data_texto(tempo.data_local(t, "Asia/Kolkata")), "2026-12-11");
  assert.equal(tempo.formata_local(t, "Asia/Kolkata", "dd/mm/aaaa hh:mi:ss"), "11/12/2026 07:00:00");
  assert.equal(tempo.segundos_entre(t, tempo.soma_segundos(t, -90)), -90);
  assert.equal(tempo.segundos_entre(0, 1999), 1);
  assert.equal(tempo.segundos_entre(0, -1999), -1);
  const mensagem = (f) => {
    try {
      f();
    } catch (e) {
      assert.ok(e instanceof ErroTitan);
      return e.message;
    }
    assert.fail("deveria abortar");
  };
  assert.equal(mensagem(() => tempo.data(2026, 2, 30)), "tempo.data: 2026-2-30 não é uma data entre os anos 1 e 9999.");
  assert.equal(
    mensagem(() => tempo.hoje("Lua/Base")),
    `tempo.hoje: 'Lua/Base' não é um fuso conhecido; use um nome IANA, como "America/Sao_Paulo".`,
  );
  assert.equal(
    mensagem(() => tempo.soma_dias(tempo.data(9999, 12, 31), 1)),
    "tempo.soma_dias: a data sai da faixa dos anos 1 a 9999.",
  );
});

test("data e data_hora no JSON e nas props, com as mensagens do Rust", () => {
  class Recibo {
    constructor(c) {
      this.dia = c.dia;
      this.criado_em = c.criado_em;
    }
    static $json = {
      nome: "Recibo",
      campos: [
        ["criado_em", "criado_em", ["data_hora", h.data_hora_le, h.data_hora_texto], null],
        ["dia", "dia", ["data", h.data_le, h.data_texto], null],
      ],
    };
  }
  const R = ["record", () => Recibo];
  const r = new Recibo({ dia: h.data_nova(2026, 12, 11), criado_em: 0 });
  const texto = '{"criado_em":"1970-01-01T00:00:00.000Z","dia":"2026-12-11"}';
  assert.equal(codifica(R, r), texto);
  assert.deepEqual(decodifica(R, texto), r);
  const falha = (json) => {
    try {
      decodifica(R, json);
    } catch (e) {
      return e.message;
    }
    assert.fail("deveria falhar");
  };
  assert.equal(
    falha('{"criado_em":"1970-01-01T00:00:00Z","dia":"11/12/2026"}'),
    `json.decodifica: no campo 'dia': esperava uma data em texto ("2026-12-11"), veio a string "11/12/2026".`,
  );
  assert.equal(
    falha('{"criado_em":0,"dia":"2026-12-11"}'),
    `json.decodifica: no campo 'criado_em': esperava uma data e hora em texto ("2026-12-11T13:45:00Z"), veio o integer 0.`,
  );
  assert.equal(le_props(R, { dia: "2026-12-11", criado_em: "1970-01-01T00:00:00Z" }).dia, 20798);
  assert.throws(() => le_props(R, { dia: 20798, criado_em: "1970-01-01T00:00:00Z" }), /esperava data em dia/);
});
