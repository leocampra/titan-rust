// T164: o decodificador do formulário, com as regras e as mensagens do
// `DoFormulario` do servidor (a paridade completa é o oráculo da
// integração, contra o servidor de verdade).
import { test } from "node:test";
import assert from "node:assert/strict";

import { decodifica_formulario, erros_do_envio } from "../js/formulario.js";
import { dec_le } from "../js/decimal.js";
import { data_le } from "../js/datas.js";

class Forma {
  constructor(variante, campos) {
    this.variante = variante;
    this.campos = campos;
  }
  static $json = { nome: "Forma", variantes: [["Pix", []], ["Cartao", []], ["Boleto", []]] };
}

class Gasto {
  constructor(c) {
    Object.assign(this, c);
  }
  static $json = {
    nome: "Gasto",
    campos: [
      ["descricao", "descricao", "string", null],
      ["valor", "valor", ["decimal", dec_le], null],
      ["dia", "dia", ["data", data_le], null],
      ["forma", "forma", ["enum", () => Forma], null],
      ["pago", "pago", "boolean", null],
      ["parcelas", "parcelas", "integer", () => 1],
      ["taxa", "taxa", ["opcional", "float"], null],
      ["nota", "nota", ["opcional", "string"], null],
      ["etiquetas", "etiquetas", ["array", "string"], null],
      ["notas", "notas", ["array", "integer"], null],
    ],
  };
  static titan_validar(self, lidos = self) {
    const erros = new Map();
    if ("descricao" in lidos) {
      if (self.descricao.length < 1) erros.set("descricao", "deve ter entre 1 e 50 caracteres");
    }
    return erros;
  }
}

const entradas = (texto) => [...new URLSearchParams(texto)];

test("os costumes do HTML, como no servidor", () => {
  const { valor, erros } = decodifica_formulario(
    Gasto,
    entradas("descricao=Luz&valor=32.90&dia=2026-12-11&forma=Pix&parcelas=&nota=&taxa=1e2&etiquetas=a&etiquetas=b"),
  );
  assert.equal(erros.size, 0);
  assert.equal(valor.descricao, "Luz");
  assert.equal(valor.valor.toString(), "32.90");
  assert.equal(valor.forma.variante, "Pix");
  assert.equal(valor.pago, false, "a caixa desmarcada não vai");
  assert.equal(valor.parcelas, 1, "vazio vale o padrão");
  assert.equal(valor.nota, null, "`string?` vazio é nil");
  assert.equal(valor.taxa, 100);
  assert.deepEqual(valor.etiquetas, ["a", "b"]);
  assert.deepEqual(valor.notas, []);
  const marcado = decodifica_formulario(Gasto, entradas("descricao=&valor=1&dia=2026-01-02&forma=Boleto&pago=on&parcelas=3"));
  assert.equal(marcado.valor.descricao, "", "o `string` aceita vazio");
  assert.equal(marcado.valor.pago, true);
  assert.equal(marcado.valor.parcelas, 3);
});

test("as mensagens do servidor, campo a campo", () => {
  const { valor, erros } = decodifica_formulario(
    Gasto,
    entradas("valor=3,5,1&dia=&forma=Dinheiro&pago=talvez&parcelas=1.5&taxa=inf&notas=1&notas=x&descricao=a\"b"),
  );
  assert.equal(valor, null);
  assert.deepEqual(Object.fromEntries(erros), {
    valor: 'esperava decimal, veio "3,5,1"',
    dia: "obrigatório",
    forma: 'esperava Forma (Pix, Cartao ou Boleto), veio "Dinheiro"',
    pago: 'esperava boolean, veio "talvez"',
    parcelas: 'esperava integer, veio "1.5"',
    taxa: 'esperava float, veio "inf"',
    notas: 'item 2: esperava integer, veio "x"',
  });
  // O texto vai como o `{:?}` do Rust.
  const { erros: e2 } = decodifica_formulario(Gasto, entradas("valor=a%0Ab%5C&dia=x&forma=Pix"));
  assert.equal(e2.get("valor"), 'esperava decimal, veio "a\\nb\\\\"');
  assert.equal(e2.get("dia"), 'esperava data, veio "x"');
  assert.equal(e2.get("descricao"), "obrigatório");
});

test("o número digitado com vírgula, como no servidor", () => {
  const le = (valor, taxa) => decodifica_formulario(Gasto, [
    ["descricao", "a"], ["valor", valor], ["taxa", taxa], ["dia", "2026-01-02"], ["forma", "Pix"],
  ]);
  for (const [digitado, valor] of [
    ["149,90", "149.90"], ["1.149,90", "1149.90"], ["12.345.678,9", "12345678.9"], ["-3,5", "-3.5"], ["0,05", "0.05"],
    ["1500,00", "1500.00"], ["149.90", "149.90"], ["1.500", "1.500"], ["7", "7"],
  ]) {
    const r = le(digitado, digitado);
    assert.equal(r.valor?.valor.toString(), valor, digitado);
    assert.equal(r.valor.taxa, Number(valor), digitado);
  }
  for (const errado of ["1,2,3", "1.23,4", "1234.567,8", "1,234.50", ",5", "5,", "a,5", "1..234,5"]) {
    const { erros } = le(errado, errado);
    assert.equal(erros.get("valor"), `esperava decimal, veio "${errado}"`);
    assert.equal(erros.get("taxa"), `esperava float, veio "${errado}"`);
  }
  // Numa página em inglês, `1,500` são mil e quinhentos: não vira um e meio.
  const em_ingles = decodifica_formulario(Gasto, entradas("descricao=a&valor=1,500&dia=2026-01-02&forma=Pix"), false);
  assert.equal(em_ingles.erros.get("valor"), 'esperava decimal, veio "1,500"');
});

test("os erros de conversão e os das regras saem juntos; o integer grande fica para o servidor", () => {
  assert.deepEqual(
    Object.fromEntries(erros_do_envio(Gasto, entradas("descricao=&valor=1&dia=2026-01-02&forma=Pix"))),
    { descricao: "deve ter entre 1 e 50 caracteres" },
  );
  assert.deepEqual(Object.fromEntries(erros_do_envio(Gasto, entradas("descricao=&valor=x&dia=2026-01-02&forma=Pix"))), {
    descricao: "deve ter entre 1 e 50 caracteres",
    valor: 'esperava decimal, veio "x"',
  });
  assert.equal(erros_do_envio(Gasto, entradas("descricao=a&valor=1&dia=2026-01-02&forma=Pix&parcelas=9007199254740993")), null);
  assert.equal(
    decodifica_formulario(Gasto, entradas("descricao=a&valor=1&dia=2026-01-02&forma=Pix&parcelas=9223372036854775808")).erros.get(
      "parcelas",
    ),
    'esperava integer, veio "9223372036854775808"',
  );
});

// ---- T175: arquivos ------------------------------------------------------------

import { le_entradas } from "../js/formulario.js";
import { Arquivo, tipo_pelos_bytes } from "../js/arquivo.js";
import * as $v from "../js/validacao.js";

class Recibo {
  constructor(c) {
    Object.assign(this, c);
  }
  static $json = {
    nome: "Recibo",
    campos: [
      ["descricao", "descricao", "string", null],
      ["foto", "foto", "arquivo", null],
      ["nota", "nota", ["opcional", "arquivo"], null],
      ["anexos", "anexos", ["array", "arquivo"], null],
    ],
  };
  static titan_validar(self, lidos = self) {
    const erros = new Map();
    if ("foto" in lidos) {
      $v.tamanho_maximo(erros, "foto", [self.foto], 20, "20 B");
      $v.tipos(erros, "foto", [self.foto], ["image/png", "application/pdf"], "PNG ou PDF");
    }
    return erros;
  }
}

const bytes = (...partes) =>
  new Uint8Array(partes.flatMap((p) => (typeof p === "string" ? [...p].map((c) => c.charCodeAt(0)) : p)));

test("o tipo do arquivo pelos bytes, como no servidor", () => {
  const casos = [
    [bytes("\x89PNG\r\n\x1a\n\0\0\0\rIHDR"), "image/png"],
    [bytes("\xFF\xD8\xFF\xE0"), "image/jpeg"],
    [bytes("GIF89a\x01\0"), "image/gif"],
    [bytes("RIFF\0\0\0\0WEBPVP8 "), "image/webp"],
    [bytes("%PDF-1.7\n"), "application/pdf"],
    [bytes("PK\x03\x04\x14\0"), "application/zip"],
    [bytes("\x1F\x8B\x08\0"), "application/gzip"],
    [bytes("\0\0\0\x20ftypavif"), "image/avif"],
    [bytes("\0\0\0\x18ftypheic"), "image/heic"],
    [bytes("\0\0\0\x18ftypisom"), "video/mp4"],
    [bytes("ID3\x04\0"), "audio/mpeg"],
    [bytes("<!doctype html><script>alert(1)</script>"), "text/plain"],
    [new TextEncoder().encode("ação").slice(0, 2), "text/plain"],
    [bytes("abc\0def"), "application/octet-stream"],
    [bytes([0xc3, 0x28, 0x41]), "application/octet-stream"],
    [bytes(""), "text/plain"],
  ];
  for (const [b, tipo] of casos) assert.equal(tipo_pelos_bytes(b), tipo);
});

test("o arquivo escolhido entra no record, e o input vazio não veio", async () => {
  const dados = new FormData();
  dados.append("descricao", "Almoço");
  dados.append("foto", new File([bytes("\x89PNG\r\n\x1a\nfoto")], "recibo.png", { type: "text/html" }));
  dados.append("nota", new File([], ""));
  dados.append("anexos", new File(["a"], "a.txt"));
  dados.append("anexos", new File(["%PDF-1.4"], "b.pdf"));
  const lidas = await le_entradas(dados);
  const { valor, erros } = decodifica_formulario(Recibo, lidas);
  assert.equal(erros.size, 0);
  assert.ok(valor.foto instanceof Arquivo);
  assert.deepEqual([valor.foto.nome, valor.foto.tipo, valor.foto.tamanho], ["recibo.png", "image/png", 12]);
  assert.equal(valor.nota, null);
  assert.deepEqual(valor.anexos.map((a) => a.tipo), ["text/plain", "application/pdf"]);
  assert.equal(erros_do_envio(Recibo, lidas).size, 0);
});

test("as regras do arquivo e o arquivo que falta", async () => {
  const sem = await le_entradas([["descricao", ""], ["foto", new File([], "")]]);
  assert.deepEqual([...erros_do_envio(Recibo, sem)], [["foto", "obrigatório"]]);
  const grande = await le_entradas([
    ["descricao", ""],
    ["foto", new File(["<svg onload=x()>".repeat(2)], "a.png", { type: "image/png" })],
  ]);
  assert.deepEqual([...erros_do_envio(Recibo, grande)], [["foto", "deve ter até 20 B"]]);
  const svg = await le_entradas([["descricao", ""], ["foto", new File(["<svg/>"], "a.png", { type: "image/png" })]]);
  assert.deepEqual([...erros_do_envio(Recibo, svg)], [["foto", "deve ser PNG ou PDF"]]);
  // Um texto num campo de arquivo (um envio urlencoded) não é arquivo.
  assert.deepEqual([...erros_do_envio(Recibo, [["descricao", ""], ["foto", "a.png"]])], [["foto", "obrigatório"]]);
});
