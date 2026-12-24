// Os casos do `titan-io` (Rust, tests/io.rs), com as mensagens do Rust
// (`No such file or directory (os error 2)`), mais o UTF-8 inválido e o BOM.

import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";

import { escrever_arquivo, ler_arquivo } from "../js/io.js";
import { ErroTitan } from "../js/nucleo.js";

const dir = mkdtempSync(join(tmpdir(), "titan-io-js-"));
after(() => rmSync(dir, { recursive: true, force: true }));

test("ler_arquivo lê o conteúdo, BOM incluído", () => {
  const p = join(dir, "existente.txt");
  writeFileSync(p, "conteudo de teste\n");
  assert.equal(ler_arquivo(p), "conteudo de teste\n");
  writeFileSync(p, "﻿ação");
  assert.equal(ler_arquivo(p), "﻿ação");
});

test("ler_arquivo inexistente: a mensagem do Rust", () => {
  const p = join(dir, "nao-existe.txt");
  assert.throws(() => ler_arquivo(p), {
    name: "ErroTitan",
    message: `não foi possível ler o arquivo '${p}': No such file or directory (os error 2)`,
  });
});

test("ler_arquivo com UTF-8 inválido", () => {
  const p = join(dir, "latin1.txt");
  writeFileSync(p, Buffer.from([0x61, 0xe7, 0x62]));
  assert.throws(() => ler_arquivo(p), {
    name: "ErroTitan",
    message: `não foi possível ler o arquivo '${p}': stream did not contain valid UTF-8`,
  });
});

test("escrever_arquivo grava o conteúdo no disco", () => {
  const p = join(dir, "escrito.txt");
  escrever_arquivo(p, "novo conteudo");
  assert.equal(readFileSync(p, "utf8"), "novo conteudo");
});

test("escrever_arquivo em diretório inexistente: a mensagem do Rust", () => {
  const p = join(dir, "subdir", "arquivo.txt");
  assert.throws(
    () => escrever_arquivo(p, "x"),
    (e) =>
      e instanceof ErroTitan &&
      e.message ===
        `não foi possível escrever o arquivo '${p}': No such file or directory (os error 2)`,
  );
});
