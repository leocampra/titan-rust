// Os casos do `titan-json` (Rust), mais os que só o JavaScript precisa: o
// formato de float do `zmij`, o float do `serde_json` sem `float_roundtrip`
// (que não é o do `Number()`), o integer além de 2^53 e o BOM. As mensagens
// esperadas foram tiradas do binário Rust (oráculo da T123).

import assert from "node:assert/strict";
import { test } from "node:test";

import { codifica, decodifica, float_json } from "../js/json.js";
import { ErroTitan } from "../js/nucleo.js";
import { dec_le, dec_de_texto } from "../js/decimal.js";
import { le_props } from "../js/props.js";

// As classes no formato que o `titanc --alvo js` gera.
class Item {
  constructor(c) {
    this.nome = c.nome;
    this.preco = c.preco;
  }
  static $json = {
    nome: "Item",
    campos: [
      ["nome", "nome", "string", null],
      ["preco", "preco", "float", null],
    ],
  };
}

class Forma {
  constructor(variante, campos) {
    this.variante = variante;
    this.campos = campos;
  }
  static $json = {
    nome: "Forma",
    variantes: [
      ["Ponto", []],
      ["Circulo", ["float"]],
      ["Retangulo", ["float", "float"]],
    ],
  };
}

class Pedido {
  constructor(c) {
    this.id = c.id;
    this.itens = c.itens;
    this.obs = c.obs;
    this.formas = c.formas;
    this.estoque = c.estoque;
    this.por_id = c.por_id;
  }
  static $json = {
    nome: "Pedido",
    campos: [
      ["id", "id", "integer", null],
      ["itens", "itens", ["array", ["record", () => Item]], null],
      ["obs", "obs", ["opcional", "string"], null],
      ["formas", "formas", ["array", ["enum", () => Forma]], null],
      ["estoque", "estoque", ["map", "string", "integer"], null],
      ["por_id", "por_id", ["map", "integer", "boolean"], null],
    ],
  };
}

// Um campo com `padrao` (T118) e um nome JSON diferente da propriedade.
class Conta {
  constructor(c) {
    this.self_titan = c.self_titan;
    this.limite = c.limite;
  }
  static $json = {
    nome: "Conta",
    campos: [
      ["self", "self_titan", "string", null],
      ["limite", "limite", "integer", () => 100],
    ],
  };
}

const PEDIDO = ["record", () => Pedido];
const ITEM = ["record", () => Item];
const FORMAS = ["array", ["enum", () => Forma]];

function pedido() {
  return new Pedido({
    id: 7,
    itens: [new Item({ nome: "caneta", preco: 2.5 }), new Item({ nome: "lápis", preco: 1 })],
    obs: null,
    formas: [new Forma("Ponto", []), new Forma("Circulo", [1.5]), new Forma("Retangulo", [2, 3])],
    estoque: new Map([
      ["b", 2],
      ["a", 1],
    ]),
    por_id: new Map([
      [10, true],
      [2, false],
    ]),
  });
}

function falha(tipo, texto) {
  try {
    decodifica(tipo, texto);
  } catch (erro) {
    assert.ok(erro instanceof ErroTitan, String(erro));
    return erro.message;
  }
  assert.fail(`decodifica(${texto}) deveria falhar`);
}

test("ida e volta de todos os tipos", () => {
  const texto = codifica(PEDIDO, pedido());
  assert.deepEqual(decodifica(PEDIDO, texto), pedido());
  assert.equal(codifica(PEDIDO, decodifica(PEDIDO, texto)), texto);
});

test("codifica ordena as chaves e marca o enum", () => {
  const texto = codifica(PEDIDO, pedido());
  assert.equal(
    texto,
    '{"estoque":{"a":1,"b":2},"formas":[{"tipo":"Ponto"},{"dados":1.5,"tipo":"Circulo"},' +
      '{"dados":[2.0,3.0],"tipo":"Retangulo"}],"id":7,"itens":[{"nome":"caneta","preco":2.5},' +
      '{"nome":"lápis","preco":1.0}],"obs":null,"por_id":{"10":true,"2":false}}',
  );
});

test("as chaves saem na ordem dos code points, não na do UTF-16", () => {
  const m = new Map(["￿", "😀", "", "z", "", "ç"].map((k, i) => [k, i]));
  assert.equal(
    codifica(["map", "string", "integer"], m),
    '{"":4,"z":3,"ç":5,"":2,"￿":0,"😀":1}',
  );
});

test("opcional ausente vira nil e padrao preenche o campo", () => {
  const p = decodifica(PEDIDO, '{"id":1,"itens":[],"formas":[],"estoque":{},"por_id":{}}');
  assert.equal(p.obs, null);
  const c = decodifica(["record", () => Conta], '{"self":"eu"}');
  assert.deepEqual(c, new Conta({ self_titan: "eu", limite: 100 }));
  assert.equal(codifica(["record", () => Conta], c), '{"limite":100,"self":"eu"}');
});

test("erro de tipo aponta o caminho com índice a partir de 1", () => {
  assert.equal(
    falha(
      PEDIDO,
      '{"id":1,"itens":[{"nome":"a","preco":1},{"nome":"b","preco":"caro"}],"formas":[],"estoque":{},"por_id":{}}',
    ),
    "json.decodifica: no campo 'itens[2].preco': esperava float, veio a string \"caro\".",
  );
});

test("campo ausente entra no caminho; repetido não", () => {
  assert.equal(
    falha(
      PEDIDO,
      '{"id":1,"itens":[{"nome":"a","preco":1},{"nome":"b"}],"formas":[],"estoque":{},"por_id":{}}',
    ),
    "json.decodifica: no campo 'itens[2].preco': o campo é obrigatório e não veio.",
  );
  assert.equal(
    falha(ITEM, '{"nome":"a","nome":"b"}'),
    "json.decodifica: o campo 'nome' veio repetido.",
  );
  assert.equal(
    falha(ITEM, "[]"),
    "json.decodifica: tamanho 0 inválido, esperava um objeto Item with 2 elements.",
  );
});

test("variante desconhecida lista as opções", () => {
  assert.equal(
    falha(FORMAS, '[{"tipo":"Ponto"},{"tipo":"Triangulo"}]'),
    "json.decodifica: no campo '[2].tipo': variante desconhecida 'Triangulo'; " +
      "esperava uma destas: Ponto, Circulo, Retangulo.",
  );
});

test("enum: dados antes do tipo, sem dados e sem tipo", () => {
  const F = ["enum", () => Forma];
  assert.deepEqual(decodifica(F, '{"dados":2.5,"tipo":"Circulo"}'), new Forma("Circulo", [2.5]));
  assert.deepEqual(decodifica(F, '{"tipo":{"Ponto":null}}'), new Forma("Ponto", []));
  assert.deepEqual(decodifica(F, '["Retangulo",[1,2]]'), new Forma("Retangulo", [1, 2]));
  // Guardados como `Content`, os dados perdem o caminho (como no Rust).
  assert.equal(
    falha(F, '{"dados":"x","tipo":"Circulo"}'),
    'json.decodifica: esperava float, veio a string "x".',
  );
  assert.equal(
    falha(F, '{"tipo":"Retangulo","dados":[1]}'),
    "json.decodifica: no campo 'dados': tamanho 1 inválido, " +
      "esperava os dados da variante Forma.Retangulo with 2 elements.",
  );
  assert.equal(
    falha(F, '{"tipo":"Circulo"}'),
    "json.decodifica: no campo 'dados': o campo é obrigatório e não veio.",
  );
  assert.equal(
    falha(F, '{"x":1}'),
    "json.decodifica: no campo 'tipo': o campo é obrigatório e não veio.",
  );
});

test("JSON malformado diz linha e coluna", () => {
  assert.equal(
    falha(["array", "integer"], "[1, 2,"),
    "json.decodifica: JSON malformado na linha 1, coluna 6: o texto acabou antes do fim do JSON.",
  );
  assert.equal(
    falha("integer", "1 2"),
    "json.decodifica: JSON malformado na linha 1, coluna 3: sobrou texto depois do JSON.",
  );
  assert.equal(falha("integer", '"x"'), 'json.decodifica: esperava integer, veio a string "x".');
  assert.equal(
    falha(["array", "boolean"], '[true,\n  tru]'),
    "json.decodifica: JSON malformado na linha 2, coluna 6: esperava true, false ou null.",
  );
  assert.equal(
    falha(ITEM, '{"nome":"a",}'),
    "json.decodifica: JSON malformado na linha 1, coluna 13: vírgula sobrando.",
  );
  assert.equal(
    falha("string", '"\\ud83d"'),
    "json.decodifica: JSON malformado na linha 1, coluna 8: unexpected end of hex escape.",
  );
});

test("o tipo errado vem antes do erro de sintaxe adiante", () => {
  assert.equal(
    falha(["array", "float"], '[1,\n  {"a": 2,\n   "b": tru}]'),
    "json.decodifica: no campo '[2]': esperava float, veio um objeto.",
  );
});

// Um enum recursivo: cada `Grupo` gasta dois níveis (o objeto e o array).
class No {
  constructor(variante, campos) {
    this.variante = variante;
    this.campos = campos;
  }
  static $json = {
    nome: "No",
    variantes: [
      ["Ponto", []],
      ["Grupo", [["array", ["enum", () => No]]]],
    ],
  };
}

test("limite de aninhamento: 128 níveis, como no serde_json", () => {
  const T = ["enum", () => No];
  const aninhado = (n) =>
    '{"tipo":"Grupo","dados":['.repeat(n) + '{"tipo":"Ponto"}' + "]}".repeat(n);
  let v = decodifica(T, aninhado(63));
  for (let i = 0; i < 63; i++) v = v.campos[0][0];
  assert.equal(v.variante, "Ponto");
  assert.equal(
    falha(T, aninhado(64)),
    "json.decodifica: JSON malformado na linha 1, coluna 1600: recursion limit exceeded.",
  );
});

test("float: o formato do zmij", () => {
  const casos = [
    [1, "1.0"],
    [100, "100.0"],
    [0.1, "0.1"],
    [1e15, "1000000000000000.0"],
    [1e16, "1e+16"],
    [0.00001, "0.00001"],
    [0.000025, "0.000025"],
    [0.000001, "1e-6"],
    [1.5e-7, "1.5e-7"],
    [5e-324, "5e-324"],
    [1.7976931348623157e308, "1.7976931348623157e+308"],
    [-0, "-0.0"],
    [0, "0.0"],
  ];
  for (const [x, texto] of casos) assert.equal(float_json(x), texto, String(x));
  assert.equal(codifica("float", Number.NaN), "null");
  assert.equal(codifica("float", Number.POSITIVE_INFINITY), "null");
});

test("float lido como o serde_json sem float_roundtrip, não como o Number()", () => {
  // Valores conferidos contra o binário Rust.
  assert.equal(float_json(decodifica("float", "18446744073709551616e-20")), "0.18446744073709553");
  assert.equal(float_json(decodifica("float", "5.3465250737232555e-135")), "5.346525073723255e-135");
  assert.equal(float_json(decodifica("float", "123456789012345680000")), "1.2345678901234567e+20");
  assert.equal(
    falha("float", "1e400"),
    "json.decodifica: JSON malformado na linha 1, coluna 5: número fora da faixa.",
  );
  assert.equal(
    falha("integer", "-0"),
    "json.decodifica: esperava integer, veio o float -0.0.",
  );
  assert.equal(
    falha("integer", "-9223372036854775809"),
    "json.decodifica: esperava integer, veio o float -9.223372036854776e+18.",
  );
});

test("integer além de 2^53: erro com caminho, mas só se o resto estiver certo", () => {
  assert.equal(
    falha(PEDIDO, '{"id":9007199254740993,"itens":[],"formas":[],"estoque":{},"por_id":{}}'),
    "json.decodifica: no campo 'id': o integer 9007199254740993 passa de ±9007199254740991, " +
      "o maior inteiro exato no JavaScript.",
  );
  assert.equal(
    falha(["map", "integer", "boolean"], '{"-9007199254740992":true}'),
    "json.decodifica: no campo '-9007199254740992': o integer -9007199254740992 passa de " +
      "±9007199254740991, o maior inteiro exato no JavaScript.",
  );
  // Um erro adiante vence: para o Rust o número é válido.
  assert.equal(
    falha("integer", "9007199254740993 x"),
    "json.decodifica: JSON malformado na linha 1, coluna 18: sobrou texto depois do JSON.",
  );
  assert.equal(decodifica("integer", "-9007199254740991"), -9007199254740991);
});

test("map com chave integer", () => {
  const T = ["map", "integer", "string"];
  assert.deepEqual(
    decodifica(T, '{"1":"a","-2":"b","1":"c"}'),
    new Map([
      [1, "c"],
      [-2, "b"],
    ]),
  );
  assert.equal(
    falha(T, '{"x":"a"}'),
    "json.decodifica: JSON malformado na linha 1, coluna 2: " +
      "invalid value: expected key to be a number in quotes.",
  );
  assert.equal(
    falha(T, '{"1.5":"a"}'),
    "json.decodifica: no campo '?': esperava integer, veio o float 1.5.",
  );
});

test("texto: escapes, surrogates e BOM preservado", () => {
  assert.equal(decodifica("string", '"a\\u00e7\\ud83d\\ude00\\/"'), "aç😀/");
  assert.equal(decodifica("string", '"﻿a"'), "﻿a");
  assert.equal(codifica("string", "\u0000\u001f\u007f \"\\"), '"\\u0000\\u001f\u007f \\"\\\\"');
  assert.equal(
    falha("integer", '"a\\nb\\t\\u0007́"'),
    'json.decodifica: esperava integer, veio a string "a\\nb\\t\\u{7}\\u{301}".',
  );
  assert.equal(
    falha("string", '"tab\there"'),
    "json.decodifica: JSON malformado na linha 1, coluna 5: caractere de controle dentro de um texto.",
  );
  assert.equal(
    falha("string", "﻿\"a\""),
    "json.decodifica: JSON malformado na linha 1, coluna 1: esperava um valor.",
  );
});

// T146: o decimal vai como string e volta só de string, com as mesmas
// mensagens do `titan-json` (os testes de lá têm os mesmos textos).
test("decimal vai e volta como string, com as mensagens do Rust", () => {
  class Preco {
    constructor(c) {
      this.valor = c.valor;
    }
    static $json = { nome: "Preco", campos: [["valor", "valor", ["decimal", dec_le], null]] };
  }
  const P = ["record", () => Preco];
  const p = new Preco({ valor: dec_de_texto("32.90") });
  assert.equal(codifica(P, p), '{"valor":"32.90"}');
  assert.equal(decodifica(P, '{"valor":"32.90"}').valor.toString(), "32.90");
  assert.equal(
    falha(P, '{"valor":32.9}'),
    'json.decodifica: no campo \'valor\': esperava um decimal em texto ("32.90"), veio o float 32.9.',
  );
  assert.equal(
    falha(P, '{"valor":"1e3"}'),
    'json.decodifica: no campo \'valor\': esperava um decimal em texto ("32.90"), veio a string "1e3".',
  );
  assert.equal(le_props(P, { valor: "7.50" }).valor.toString(), "7.50");
  assert.throws(() => le_props(P, { valor: 7.5 }), /esperava decimal em valor/);
});


test("modelo: relação não carregada e campo privado (T148)", () => {
  class Categoria {
    constructor(c) {
      this.id = c.id;
      this.nome = c.nome;
    }
    static $json = {
      nome: "Categoria",
      campos: [
        ["id", "id", "integer", () => 0],
        ["nome", "nome", "string", null],
      ],
    };
  }
  class Gasto {
    constructor(c) {
      this.id = c.id;
      this.categoria_id = c.categoria_id;
      this.categoria = c.categoria;
      this.senha = c.senha;
    }
    static $json = {
      nome: "Gasto",
      campos: [
        ["id", "id", "integer", () => 0],
        ["categoria_id", "categoria_id", "integer", null],
        ["categoria", "categoria", ["relacao", ["record", () => Categoria]], () => undefined],
        ["senha", "senha", "string", null, true],
      ],
    };
  }
  const G = ["record", () => Gasto];
  const g = new Gasto({ id: 1, categoria_id: 2, categoria: undefined, senha: "x" });
  // O privado e a relação não carregada ficam de fora.
  assert.equal(codifica(G, g), '{"categoria_id":2,"id":1}');
  g.categoria = new Categoria({ id: 2, nome: "Casa" });
  assert.equal(codifica(G, g), '{"categoria":{"id":2,"nome":"Casa"},"categoria_id":2,"id":1}');
  // Na leitura, como o `Relacao<T>` do Rust: ausente ou `null` é a não
  // carregada; o privado continua obrigatório (o Rust não decodifica modelo).
  const lido = decodifica(G, '{"id":1,"categoria_id":2,"senha":"y"}');
  assert.equal(lido.categoria, undefined);
  assert.equal(decodifica(G, '{"id":1,"categoria_id":2,"categoria":null,"senha":"y"}').categoria, undefined);
  assert.equal(
    decodifica(G, '{"id":1,"categoria_id":2,"categoria":{"id":2,"nome":"Casa"},"senha":"y"}').categoria.nome,
    "Casa",
  );
  // Nas props, que o servidor escreveu sem o privado, ele é tolerado.
  const p = le_props(G, { id: 1, categoria_id: 2 });
  assert.equal(p.senha, undefined);
  assert.equal(p.categoria, undefined);
  assert.equal(le_props(G, { id: 1, categoria_id: 2, categoria: { id: 2, nome: "Casa" } }).categoria.nome, "Casa");
});
