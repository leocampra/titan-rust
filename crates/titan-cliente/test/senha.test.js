// T195: o medidor de força. O botão e o que aparece na página são conferidos
// no navegador (`e2e/navegador/contas.spec.mjs`).
import { test } from "node:test";
import assert from "node:assert/strict";

import { forca } from "../js/senha.js";

test("o que não acrescenta nada não conta", () => {
  assert.equal(forca(""), 0);
  // Curta: o módulo de contas pede 12.
  for (const s of ["a", "Yh7#kq0Lw!z"]) assert.equal(forca(s), 1, s);
  // Repetição e sequência, que o servidor também recusa.
  for (const s of ["aaaaaaaaaaaaaaaaaaaa", "AbcAbcAbcAbcAbc", "123456789012345", "zyxwvutsrqponm"]) {
    assert.equal(forca(s), 1, s);
  }
});

test("a força cresce com o tamanho", () => {
  assert.equal(forca("senha1234567"), 2);
  assert.equal(forca("Yh7#kq0Lw!zP"), 3);
  assert.equal(forca("correta cavalo bateria"), 4);
  assert.equal(forca("ação de graças às sete"), 4);
});
