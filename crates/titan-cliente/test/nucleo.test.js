// Os casos do `titan-runtime` (Rust), um a um, mais os que só o JavaScript
// precisa: a faixa do integer, a formatação de float e a ordem de texto.

import assert from "node:assert/strict";
import { test } from "node:test";

import {
  ErroTitan,
  segmento,
  array_get,
  array_len,
  array_set,
  band,
  bnot,
  bor,
  bxor,
  caracteres,
  carregada,
  clonar,
  compara_texto,
  concat,
  definir_saida,
  div_inteiro,
  float_para_inteiro,
  float_para_texto,
  idiv,
  igual,
  inteiro,
  map_get,
  map_len,
  map_set,
  print,
  resto_inteiro,
  shl,
  shr,
  string_len,
  valor_array,
  valor_boolean,
  valor_float,
  valor_integer,
  valor_map,
  valor_nil,
  valor_opcional,
  valor_record,
  valor_string,
  value_to_boolean,
  value_to_float,
  value_to_integer,
  value_to_string,
  value_type_name,
} from "../js/nucleo.js";

/** Confere que `f` para o programa com exatamente esta mensagem. */
function aborta(f, mensagem) {
  assert.throws(f, (e) => e instanceof ErroTitan && e.message === mensagem);
}

// ---- print e concat ----------------------------------------------------------

test("concat junta as duas partes e preserva UTF-8", () => {
  assert.equal(concat("Olá, ", "mundo!"), "Olá, mundo!");
  const s = concat("informa", "ção");
  assert.equal(s, "informação");
  assert.equal(caracteres(s), 10);
  assert.equal(concat("", "titan"), "titan");
  assert.equal(concat("titan", ""), "titan");
});

test("print escreve a linha no destino da saída", () => {
  const linhas = [];
  const anterior = definir_saida((l) => linhas.push(l));
  try {
    print("Olá, mundo!");
    print("");
  } finally {
    definir_saida(anterior);
  }
  assert.deepEqual(linhas, ["Olá, mundo!", ""]);
});

// ---- array ---------------------------------------------------------------------

test("array_get na faixa válida", () => {
  const v = [10, 20, 30];
  assert.equal(array_get(v, 1), 10);
  assert.equal(array_get(v, 2), 20);
  assert.equal(array_get(v, 3), 30);
});

test("array_get com índice 0, negativo e além do fim", () => {
  const v = [10, 20, 30];
  aborta(() => array_get(v, 0), "índice 0 inválido: arrays em Titan começam em 1");
  aborta(() => array_get(v, -1), "índice -1 fora da faixa (array tem 3 elementos)");
  aborta(() => array_get(v, 4), "índice 4 fora da faixa (array tem 3 elementos)");
  aborta(() => array_get([], 1), "índice 1 fora da faixa (array tem 0 elementos)");
});

test("array_set escreve, acrescenta em #v + 1 e recusa o resto", () => {
  const v = [10, 20, 30];
  array_set(v, 1, 100);
  array_set(v, 3, 300);
  assert.deepEqual(v, [100, 20, 300]);
  array_set(v, 4, 40);
  assert.deepEqual(v, [100, 20, 300, 40]);
  const vazio = [];
  array_set(vazio, 1, 42);
  assert.deepEqual(vazio, [42]);
  aborta(() => array_set(v, 0, 1), "índice 0 inválido: arrays em Titan começam em 1");
  aborta(
    () => array_set(v, -2, 1),
    "índice -2 fora da faixa (array tem 4 elementos; só é possível escrever em 1..4 ou fazer append em 5)",
  );
  aborta(
    () => array_set(v, 6, 1),
    "índice 6 fora da faixa (array tem 4 elementos; só é possível escrever em 1..4 ou fazer append em 5)",
  );
});

test("array_len e string_len (bytes, não caracteres)", () => {
  assert.equal(array_len([1, 2, 3]), 3);
  assert.equal(array_len([]), 0);
  assert.equal(string_len("abc"), 3);
  assert.equal(string_len("ção"), 5);
  assert.equal(string_len("€"), 3);
  assert.equal(string_len("😀"), 4);
  assert.equal(caracteres("😀a"), 2);
});

// ---- map -------------------------------------------------------------------------

test("map com chave string e integer", () => {
  const m = new Map();
  map_set(m, "a", 1);
  assert.equal(map_get(m, "a"), 1);
  map_set(m, "a", 2);
  assert.equal(map_get(m, "a"), 2);
  assert.equal(map_len(m), 1);
  aborta(() => map_get(m, "b"), "chave não encontrada no map");
  const n = new Map();
  map_set(n, 1, "um");
  assert.equal(map_get(n, 1), "um");
  aborta(() => map_get(n, 2), "chave não encontrada no map");
});

// ---- integer -----------------------------------------------------------------------

test("idiv com operandos positivos, sinais opostos e dois negativos", () => {
  assert.equal(idiv(7, 2), 3);
  assert.equal(idiv(6, 3), 2);
  assert.equal(idiv(0, 5), 0);
  assert.equal(idiv(-7, 2), -4);
  assert.equal(idiv(7, -2), -4);
  assert.equal(idiv(-6, 2), -3);
  assert.equal(idiv(6, -2), -3);
  assert.equal(idiv(-7, -2), 3);
  assert.equal(idiv(-6, -3), 2);
  assert.equal(idiv(10, -1), -10);
  assert.ok(Object.is(idiv(0, -1), 0), "nunca -0");
});

test("idiv e divisão inteira por zero erram em português", () => {
  aborta(() => idiv(1, 0), "divisão inteira por zero");
  aborta(() => div_inteiro(1, 0), "divisão inteira por zero");
  aborta(() => resto_inteiro(1, 0), "resto de divisão inteira por zero");
});

test("/ e % de integer truncam como no Rust", () => {
  assert.equal(div_inteiro(7, 2), 3);
  assert.equal(div_inteiro(-7, 2), -3);
  assert.equal(resto_inteiro(-7, 2), -1);
  assert.equal(resto_inteiro(7, -2), 1);
  assert.ok(Object.is(resto_inteiro(-4, 2), 0), "nunca -0");
  assert.equal(div_inteiro(Number.MAX_SAFE_INTEGER, 3), 3002399751580330);
});

test("shift usual, negativo, fora da faixa e lógico", () => {
  assert.equal(shl(1, 10), 1024);
  assert.equal(shr(1024, 10), 1);
  assert.equal(shl(5, 0), 5);
  assert.equal(shr(5, 0), 5);
  assert.equal(shl(1024, -10), 1);
  assert.equal(shr(1, -10), 1024);
  assert.equal(shl(1, 64), 0);
  assert.equal(shl(1, 1000), 0);
  assert.equal(shr(1, 64), 0);
  assert.equal(shl(1, -64), 0);
  assert.equal(shr(-1, -1000), 0);
  assert.equal(shr(-1, 63), 1);
  assert.equal(shr(-1, 12), 4503599627370495);
});

test("bits em 64 bits, não nos 32 do JavaScript", () => {
  assert.equal(band(2 ** 40 + 5, 2 ** 40 + 3), 2 ** 40 + 1);
  assert.equal(bor(2 ** 40, 1), 2 ** 40 + 1);
  assert.equal(bxor(-1, 0), -1);
  assert.equal(bnot(0), -1);
  assert.equal(bnot(-1), 0);
});

test("integer fora da faixa segura para o programa", () => {
  const msg =
    "integer fora da faixa: o resultado passa de ±9007199254740991, o maior inteiro exato no JavaScript.";
  aborta(() => inteiro(Number.MAX_SAFE_INTEGER + 1), msg);
  aborta(() => inteiro(2 ** 53 * 4), msg);
  aborta(() => inteiro(-(2 ** 60)), msg);
  aborta(() => shl(1, 60), msg);
  aborta(() => bnot(Number.MAX_SAFE_INTEGER), msg);
  assert.equal(inteiro(Number.MAX_SAFE_INTEGER), Number.MAX_SAFE_INTEGER);
  assert.equal(inteiro(-Number.MAX_SAFE_INTEGER), -Number.MAX_SAFE_INTEGER);
  assert.ok(Object.is(inteiro(-0), 0));
});

test("float as integer trunca, NaN vira 0 e fora da faixa para", () => {
  assert.equal(float_para_inteiro(3.9), 3);
  assert.equal(float_para_inteiro(-3.9), -3);
  assert.ok(Object.is(float_para_inteiro(-0.5), 0));
  assert.equal(float_para_inteiro(NaN), 0);
  aborta(
    () => float_para_inteiro(1e20),
    "float fora da faixa do integer: 100000000000000000000 passa de ±9007199254740991, o maior inteiro exato no JavaScript.",
  );
});

// ---- float como texto -------------------------------------------------------------

test("float sai como o Display do Rust", () => {
  // Pares conferidos contra um binário Rust (`println!("{v}")`).
  const casos = [
    [0, "0"],
    [-0, "-0"],
    [1, "1"],
    [5, "5"],
    [-5, "-5"],
    [2.5, "2.5"],
    [0.1, "0.1"],
    [0.1 + 0.2, "0.30000000000000004"],
    [1e21, "1000000000000000000000"],
    [1e22, "10000000000000000000000"],
    [1e-7, "0.0000001"],
    [5e-324, "0." + "0".repeat(323) + "5"],
    [123456789.125, "123456789.125"],
    [-3.75, "-3.75"],
    [1 / 3, "0.3333333333333333"],
    [9007199254740992, "9007199254740992"],
    [1e15 + 0.3, "1000000000000000.3"],
    [1e15 + 0.75, "1000000000000000.8"],
    [100, "100"],
    [1e-6, "0.000001"],
    [4.35, "4.35"],
    [Math.SQRT2, "1.4142135623730951"],
    [NaN, "NaN"],
    [Infinity, "inf"],
    [-Infinity, "-inf"],
  ];
  for (const [v, esperado] of casos) assert.equal(float_para_texto(v), esperado, String(v));
  assert.equal(float_para_texto(Number.MAX_VALUE).length, 309);
});

// ---- texto ------------------------------------------------------------------------

test("texto compara na ordem dos code points, como o Rust", () => {
  assert.equal(compara_texto("a", "b"), -1);
  assert.equal(compara_texto("b", "a"), 1);
  assert.equal(compara_texto("ab", "ab"), 0);
  assert.equal(compara_texto("ab", "abc"), -1);
  // U+FF01 (fora dos substitutos) vem antes de um emoji (U+1F600); o `<` do
  // JavaScript diria o contrário.
  assert.equal(compara_texto("！", "😀"), -1);
  assert.equal("！" < "😀", false);
});

// ---- semântica de valor ------------------------------------------------------------

test("clonar copia fundo e mantém a classe do record", () => {
  class Ponto {
    constructor(x, tags) {
      this.x = x;
      this.tags = tags;
    }
  }
  const p = new Ponto(1, ["a"]);
  const m = new Map([["k", [p]]]);
  const c = clonar(m);
  c.get("k")[0].x = 99;
  c.get("k")[0].tags.push("b");
  assert.equal(p.x, 1);
  assert.deepEqual(p.tags, ["a"]);
  assert.ok(c.get("k")[0] instanceof Ponto);
  assert.equal(clonar(null), null);
  assert.equal(clonar(3), 3);
});

test("igual é estrutural, nominal no record, e NaN não é igual", () => {
  class A {
    constructor(x) {
      this.x = x;
    }
  }
  class B {
    constructor(x) {
      this.x = x;
    }
  }
  assert.ok(igual([1, [2]], [1, [2]]));
  assert.ok(!igual([1, 2], [2, 1]));
  assert.ok(igual(new Map([["a", 1], ["b", 2]]), new Map([["b", 2], ["a", 1]])));
  assert.ok(!igual(new Map([["a", 1]]), new Map([["a", 2]])));
  assert.ok(igual(new A(1), new A(1)));
  assert.ok(!igual(new A(1), new B(1)));
  assert.ok(!igual(NaN, NaN));
  assert.ok(igual(null, null));
  assert.ok(!igual(null, 0));
});

// ---- value ---------------------------------------------------------------------------

test("value desce para a variante guardada", () => {
  assert.equal(value_to_integer(valor_integer(42)), 42);
  assert.equal(value_to_float(valor_float(2.5)), 2.5);
  assert.equal(value_to_boolean(valor_boolean(true)), true);
  assert.equal(value_to_string(valor_string("oi")), "oi");
});

test("value de variante errada erra em português, sem converter número", () => {
  aborta(
    () => value_to_integer(valor_string("oi")),
    "`value` não guarda um integer: guarda um string",
  );
  aborta(() => value_to_string(valor_nil()), "`value` não guarda um string: guarda um nil");
  aborta(() => value_to_float(valor_integer(3)), "`value` não guarda um float: guarda um integer");
  aborta(() => value_to_integer(valor_float(3)), "`value` não guarda um integer: guarda um float");
  aborta(
    () => value_to_string(valor_integer(42)),
    "`value` não guarda um string: guarda um integer",
  );
});

test("value: map como conjunto, record nominal, array ordenado", () => {
  const a = valor_map([
    [valor_string("a"), valor_integer(1)],
    [valor_string("b"), valor_integer(2)],
  ]);
  const b = valor_map([
    [valor_string("b"), valor_integer(2)],
    [valor_string("a"), valor_integer(1)],
  ]);
  assert.ok(igual(a, b));
  assert.ok(!igual(valor_map([[valor_string("a"), valor_integer(1)]]), a));
  const campos = [["x", valor_integer(1)]];
  assert.ok(!igual(valor_record("Ponto", campos), valor_record("Outro", campos)));
  assert.ok(igual(valor_record("Ponto", campos), valor_record("Ponto", clonar(campos))));
  assert.ok(
    !igual(
      valor_array([valor_integer(1), valor_integer(2)]),
      valor_array([valor_integer(2), valor_integer(1)]),
    ),
  );
  // integer e float guardados nunca são iguais, ainda que o Number seja.
  assert.ok(!igual(valor_integer(1), valor_float(1)));
});

test("value_type_name cobre as variantes", () => {
  assert.equal(value_type_name(valor_nil()), "nil");
  assert.equal(value_type_name(valor_integer(1)), "integer");
  assert.equal(value_type_name(valor_opcional(valor_integer(1))), "opcional");
});

// Achado pelo oráculo do selfhost (T124): com `process.exit()` no fim, o que
// não coube no buffer do pipe se perdia quando o leitor era mais lento que o
// programa — com 16 processos em paralelo, a saída do `titanself` saía cortada.
test("executar não corta a saída num pipe lido devagar", async () => {
  const { spawn } = await import("node:child_process");
  const nucleo = new URL("../js/nucleo.js", import.meta.url).href;
  const programa = `import { executar, print } from ${JSON.stringify(nucleo)};
await executar(() => { for (let i = 0; i < 20000; i++) print("linha " + i + " " + "x".repeat(50)); return 3; }, []);`;
  const filho = spawn(process.execPath, ["--input-type=module", "-e", programa]);
  const fechou = new Promise((pronto) => filho.on("close", pronto));
  filho.stdout.pause();
  await new Promise((pronto) => setTimeout(pronto, 300));
  let bytes = 0;
  filho.stdout.on("data", (d) => (bytes += d.length));
  filho.stdout.resume();
  assert.equal(await fechou, 3);
  let esperado = 0;
  for (let i = 0; i < 20000; i++) esperado += `linha ${i} ${"x".repeat(50)}`.length + 1;
  assert.equal(bytes, esperado);
});

test("string_len com cache: textos longos alternados não se confundem", () => {
  const ascii = "a".repeat(100);
  const acentos = "ç".repeat(100);
  const emoji = "😀".repeat(50); // 100 unidades UTF-16, como os outros dois
  for (let i = 0; i < 3; i++) {
    assert.equal(string_len(ascii), 100);
    assert.equal(string_len(acentos), 200);
    assert.equal(string_len(emoji), 200);
    assert.equal(string_len(ascii.slice(1) + "é"), 101);
  }
  assert.equal(string_len("curto ç"), 8);
});

test("relação de modelo não carregada aborta com o que fazer (T148)", () => {
  aborta(
    () => carregada(undefined, "Gasto", "categoria"),
    "a relação 'categoria' de 'Gasto' não foi carregada: busque com `com(categoria)`.",
  );
  // Carregada com `nil` (pertence a opcional) é um valor.
  assert.equal(carregada(null, "Gasto", "conta"), null);
  const c = { nome: "Casa" };
  assert.equal(carregada(c, "Gasto", "categoria"), c);
  assert.ok(igual(clonar({ a: undefined }), { a: undefined }));
});

test("segmento: o argumento de rota() como no html::segmento do Rust (T158)", () => {
  assert.equal(segmento(42), "42");
  assert.equal(segmento(-7), "-7");
  assert.equal(segmento("a b/c?d#e%f"), "a%20b%2Fc%3Fd%23e%25f");
  assert.equal(segmento("pão"), "p%C3%A3o");
  assert.equal(segmento("A-z_0.9~"), "A-z_0.9~");
  assert.equal(segmento(".."), "%2E%2E");
  assert.equal(segmento("."), "%2E");
  assert.equal(segmento(""), "");
});
