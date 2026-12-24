// Os casos do `titan-tempo` (Rust), com as mesmas mensagens.

import assert from "node:assert/strict";
import { test } from "node:test";

import { ErroTitan } from "../js/nucleo.js";
import { duracao_ms, esperar } from "../js/tempo.js";

test("duracao_ms lê as quatro unidades", () => {
  assert.equal(duracao_ms("250ms"), 250);
  assert.equal(duracao_ms(" 2s "), 2000);
  assert.equal(duracao_ms("1m"), 60000);
  assert.equal(duracao_ms("1h"), 3600000);
  assert.equal(duracao_ms("+3s"), 3000);
  assert.equal(duracao_ms("4 ms"), 4);
});

test("duração inválida é erro em português", () => {
  for (const ruim of ["", "abc", "10", "-1s", "1.5s", "99999999999999999h"]) {
    assert.throws(
      () => duracao_ms(ruim),
      (e) =>
        e instanceof ErroTitan &&
        e.message ===
          `tempo.duracao_ms: '${ruim}' não é uma duração; use um inteiro seguido de ms, s, m ou h (ex.: "250ms", "2s").`,
      ruim,
    );
  }
});

test("duração válida no Rust, além do integer exato do JavaScript", () => {
  assert.throws(() => duracao_ms("9007199254740992ms"), /integer fora da faixa/);
});

test("esperar: zero volta, negativo é erro", async () => {
  assert.equal(await esperar(0), undefined);
  await assert.rejects(esperar(-5), {
    name: "ErroTitan",
    message: "tempo.esperar: o tempo não pode ser negativo (-5 ms).",
  });
  const inicio = Date.now();
  await esperar(20);
  assert.ok(Date.now() - inicio >= 15);
});
