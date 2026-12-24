// O runtime das telas (T139): a decisão de quais cliques viram navegação
// entre telas, e a leitura do envelope (módulo, componente e props).

import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { after, test } from "node:test";

import { abrir, destinoDoClique } from "../js/tela.js";
import { Documento } from "../oraculo/render/dom.js";

const local = new URL("https://app.exemplo/tarefas?pagina=2");

function clique(html, opcoes = {}) {
  const doc = new Documento();
  const corpo = doc.createElement("body");
  doc.appendChild(corpo);
  corpo.innerHTML = html;
  const alvo = [...corpo.descendentes()].find((n) => n.nodeType === 1 && n.hasAttribute("id"));
  return destinoDoClique({ button: 0, target: alvo, ...opcoes }, local);
}

test("o clique num link da mesma origem vai para a próxima tela", () => {
  assert.equal(clique("<a href=\"/tarefas/3\" id=\"x\">t</a>").href, "https://app.exemplo/tarefas/3");
  assert.equal(clique("<a href=\"?pagina=3\"><span id=\"x\">t</span></a>").href, "https://app.exemplo/tarefas?pagina=3");
  assert.equal(clique("<a href=\"/a\" target=\"_self\" id=\"x\">t</a>").href, "https://app.exemplo/a");
});

test("o navegador cuida dos outros cliques", () => {
  for (const html of [
    "<a href=\"https://outro.exemplo/a\" id=\"x\">t</a>",
    "<a href=\"/a\" target=\"_blank\" id=\"x\">t</a>",
    "<a href=\"/a.pdf\" download id=\"x\">t</a>",
    "<a href=\"/sair\" data-titan-recarga id=\"x\">t</a>",
    "<a href=\"#topo\" id=\"x\">t</a>",
    "<a id=\"x\">sem href</a>",
    "<button id=\"x\">b</button>",
  ]) {
    assert.equal(clique(html), null, html);
  }
  for (const opcoes of [{ ctrlKey: true }, { metaKey: true }, { shiftKey: true }, { button: 1 }, { defaultPrevented: true }]) {
    assert.equal(clique("<a href=\"/a\" id=\"x\">t</a>", opcoes), null, JSON.stringify(opcoes));
  }
});

const dir = mkdtempSync(join(tmpdir(), "titan-tela-"));
after(() => rmSync(dir, { recursive: true, force: true }));

test("abrir importa o módulo e lê as props nas classes dele", async () => {
  mkdirSync(join(dir, "titan"));
  writeFileSync(
    join(dir, "app.js"),
    `export class Item { constructor(c) { this.nome = c.nome; }
       static $json = { nome: "Item", campos: [["nome", "nome", "string", null]] }; }
     export class Lista { constructor(c) { this.itens = c.itens; this.total = c.total; }
       static $json = { nome: "Lista", campos: [["itens", "itens", ["array", ["record", () => Item]], null], ["total", "total", "integer", null]] }; }
     export class ListaInstancia { static titan_novo(p) { return { p }; } }`,
  );
  const base = pathToFileURL(join(dir, "titan", "tela.js")).href;
  const { Instancia, props } = await abrir({ modulo: "app.js", componente: "Lista", props: { itens: [{ nome: "a" }], total: 1 } }, base);
  assert.equal(Instancia.name, "ListaInstancia");
  assert.equal(props.constructor.name, "Lista");
  assert.equal(props.itens[0].constructor.name, "Item");
  assert.equal(props.total, 1);
  await assert.rejects(abrir({ modulo: "app.js", componente: "Lista", props: { itens: [], total: "x" } }, base));
  await assert.rejects(abrir({ modulo: "../segredo.js", componente: "Lista", props: {} }, base), /módulo de tela inválido/);
  await assert.rejects(abrir({ modulo: "app.js", componente: "Sumido", props: {} }, base), /não tem o componente Sumido/);
});
