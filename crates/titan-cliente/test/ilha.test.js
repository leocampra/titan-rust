// As ilhas (T140): cada gatilho de `carregar` e a montagem a partir dos
// atributos de `<titan-ilha>`.

import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { after, test } from "node:test";

import { aguardar, montarIlha } from "../js/ilha.js";
import { clicar, disparar, Documento } from "../oraculo/render/dom.js";

function elemento() {
  const doc = new Documento();
  const el = doc.createElement("titan-ilha");
  doc.appendChild(el);
  return el;
}

test("imediato (e gatilho desconhecido) monta na hora", () => {
  for (const gatilho of ["imediato", "outro", null]) {
    let montou = 0;
    aguardar(elemento(), gatilho, () => montou++, {});
    assert.equal(montou, 1, String(gatilho));
  }
});

test("visivel espera o IntersectionObserver, e monta uma vez", () => {
  const observadores = [];
  class Observador {
    constructor(f) {
      this.f = f;
      this.desligado = false;
      observadores.push(this);
    }
    observe(el) {
      this.el = el;
    }
    disconnect() {
      this.desligado = true;
    }
  }
  let montou = 0;
  const el = elemento();
  aguardar(el, "visivel", () => montou++, { IntersectionObserver: Observador });
  assert.equal(montou, 0);
  assert.equal(observadores[0].el, el);
  observadores[0].f([{ isIntersecting: false }]);
  assert.equal(montou, 0);
  observadores[0].f([{ isIntersecting: true }]);
  observadores[0].f([{ isIntersecting: true }]);
  assert.equal(montou, 1);
  assert.ok(observadores[0].desligado);
  // Sem IntersectionObserver, monta na hora.
  aguardar(elemento(), "visivel", () => montou++, {});
  assert.equal(montou, 2);
});

test("ocioso usa o requestIdleCallback, ou um setTimeout onde não houver", () => {
  const pendentes = [];
  let montou = 0;
  aguardar(elemento(), "ocioso", () => montou++, { requestIdleCallback: (f) => pendentes.push(f) });
  assert.equal(montou, 0);
  pendentes.pop()();
  assert.equal(montou, 1);
  aguardar(elemento(), "ocioso", () => montou++, { setTimeout: (f, ms) => pendentes.push([f, ms]) });
  const [f, ms] = pendentes.pop();
  assert.equal(ms, 200);
  f();
  assert.equal(montou, 2);
});

test("interacao monta no primeiro sinal de uso, uma vez", () => {
  let montou = 0;
  const el = elemento();
  aguardar(el, "interacao", () => montou++, {});
  disparar(el, "click");
  assert.equal(montou, 0);
  disparar(el, "pointerover");
  disparar(el, "focusin");
  assert.equal(montou, 1);
});

const dir = mkdtempSync(join(tmpdir(), "titan-ilha-"));
after(() => rmSync(dir, { recursive: true, force: true }));

test("montarIlha lê módulo, componente e props dos atributos e monta por cima", async () => {
  mkdirSync(join(dir, "titan"));
  writeFileSync(
    join(dir, "ui.js"),
    `export class Contador { constructor(c) { this.inicio = c.inicio; }
       static $json = { nome: "Contador", campos: [["inicio", "inicio", "integer", null]] }; }
     export class ContadorInstancia {
       static titan_novo(p) { return { n: p.inicio }; }
       static titan_soma(self) { self.n += 1; }
       static titan_titan_visao(self) { return '<button data-t-click="soma">' + self.n + '</button>'; } }`,
  );
  const el = elemento();
  el.setAttribute("modulo", "ui.js");
  el.setAttribute("componente", "Contador");
  el.setAttribute("data-props", "{\"inicio\":4}");
  el.innerHTML = "<button data-t-click=\"soma\">4</button>";
  const botao = el.firstChild;
  const ilha = await montarIlha(el, pathToFileURL(join(dir, "titan", "ilha.js")).href);
  assert.equal(el.firstChild, botao);
  clicar(botao);
  assert.equal(ilha.instancia.n, 5);
  assert.equal(el.innerHTML, "<button data-t-click=\"soma\">5</button>");
});
