// O cliente dos componentes (T138): montagem por cima do HTML do servidor,
// eventos delegados por `data-t-*` e o morph, num DOM mínimo
// (`oraculo/render/dom.js`). As classes aqui têm a forma do que o `titanc`
// gera para `componente X` (`XInstancia.titan_novo`, os métodos
// `titan_<f>(self)` e `titan_titan_visao(self, filhos)`).

import assert from "node:assert/strict";
import { test } from "node:test";

import { aplica, montar, morfa, RAIZ } from "../js/componente.js";
import { titan_html } from "../js/nucleo.js";
import { clicar, disparar, Documento, normaliza } from "../oraculo/render/dom.js";

class ContadorInstancia {
  static titan_novo(props) {
    return { rotulo: props.rotulo, n: props.n, itens: [...props.itens] };
  }

  static titan_soma(self) {
    self.n += 1;
    self.itens.push(`item ${self.n}`);
  }

  static titan_tira(self) {
    self.n -= 1;
    self.itens.pop();
  }

  static titan_titan_visao(self, filhos) {
    const lista = self.itens.map((i) => `<li>${titan_html(i)}</li>`).join("");
    return (
      `<p class="${self.n % 2 ? "impar" : "par"}">${titan_html(self.rotulo)}: ${self.n}</p>` +
      `<input type="text" name="livre"><input type="text" value="${self.n}" name="n">` +
      `<input type="checkbox"${self.n > 2 ? " checked" : ""}>` +
      `<ul>${lista || "<li>nada</li>"}</ul>` +
      `<button data-t-click="soma">+</button><button data-t-click="tira">-</button>` +
      `<button data-t-click="sumida">?</button>${filhos}`
    );
  }
}

function pagina(html) {
  const doc = new Documento();
  const raiz = doc.createElement("main");
  doc.appendChild(raiz);
  raiz.innerHTML = html;
  return raiz;
}

const props = { rotulo: "Itens <&>", n: 1, itens: ["item 1"] };
const botao = (raiz, f) => raiz.querySelectorAll("[data-t-click]").find((b) => b.getAttribute("data-t-click") === f);

test("montar por cima do HTML do servidor não troca nenhum nó", () => {
  const html = ContadorInstancia.titan_titan_visao(ContadorInstancia.titan_novo(props), "");
  const raiz = pagina(html);
  const antes = [...raiz.descendentes()];
  montar(raiz, ContadorInstancia, props);
  assert.deepEqual([...raiz.descendentes()], antes);
  assert.equal(raiz.innerHTML, normaliza(html));
  assert.ok(raiz.hasAttribute(RAIZ));
});

test("o evento chama a função e redesenha só o que mudou, nos mesmos nós", () => {
  const raiz = pagina(ContadorInstancia.titan_titan_visao(ContadorInstancia.titan_novo(props), ""));
  const { instancia } = montar(raiz, ContadorInstancia, props);
  const p = raiz.firstChild;
  const [livre, campoN] = raiz.querySelectorAll("[name]");
  livre.value = "digitado";

  clicar(botao(raiz, "soma"));
  assert.equal(instancia.n, 2);
  assert.equal(raiz.firstChild, p);
  assert.equal(p.getAttribute("class"), "par");
  assert.equal(p.firstChild.nodeValue, "Itens <&>: 2");
  // O campo sem valor no template guarda o que o usuário digitou; o campo
  // cujo `value` o template mudou mostra o valor novo.
  assert.equal(livre.value, "digitado");
  assert.equal(campoN.value, "2");
  assert.equal(raiz.querySelectorAll("[name]")[1], campoN);
  const esperado = ContadorInstancia.titan_titan_visao(instancia, "");
  assert.equal(raiz.innerHTML, normaliza(esperado));
});

test("a lista cresce, encolhe e troca de forma", () => {
  const raiz = pagina(ContadorInstancia.titan_titan_visao(ContadorInstancia.titan_novo(props), ""));
  const { instancia } = montar(raiz, ContadorInstancia, props);
  const ul = () => [...raiz.descendentes()].find((n) => n.localName === "ul");
  const primeiro = ul().firstChild;
  for (let k = 0; k < 3; k++) clicar(botao(raiz, "soma"));
  assert.equal(ul().childNodes.length, 4);
  assert.equal(ul().firstChild, primeiro);
  for (let k = 0; k < 4; k++) clicar(botao(raiz, "tira"));
  assert.equal(instancia.itens.length, 0);
  assert.equal(ul().innerHTML, "<li>nada</li>");
  assert.equal(raiz.innerHTML, normaliza(ContadorInstancia.titan_titan_visao(instancia, "")));
});

test("checked: o template manda quando muda; senão fica o clique do usuário", () => {
  const raiz = pagina(ContadorInstancia.titan_titan_visao(ContadorInstancia.titan_novo(props), ""));
  montar(raiz, ContadorInstancia, props);
  const caixa = raiz.querySelectorAll("[type]").find((c) => c.getAttribute("type") === "checkbox");
  clicar(caixa);
  assert.equal(caixa.checked, true);
  // n = 2: o template segue sem `checked`, e a marca do usuário fica.
  clicar(botao(raiz, "soma"));
  assert.equal(caixa.checked, true);
  // n = 3: o template passa a ter `checked`.
  clicar(botao(raiz, "soma"));
  assert.ok(caixa.hasAttribute("checked"));
  assert.equal(caixa.checked, true);
  // n = 2: o template tira `checked`, e a caixa desmarca.
  clicar(botao(raiz, "tira"));
  assert.equal(caixa.hasAttribute("checked"), false);
  assert.equal(caixa.checked, false);
});

// T165: o evento passa o valor do campo ou a caixa marcada; o morph não
// mexe no que o usuário digitou quando o template devolve o mesmo valor.
class FiltroInstancia {
  static titan_novo() {
    return { texto: "", so: false, vezes: 0 };
  }

  static titan_filtra(self, valor) {
    self.texto = valor;
    self.vezes += 1;
  }

  static titan_marca(self, marcada) {
    self.so = marcada;
  }

  static titan_titan_visao(self) {
    return (
      `<input data-t-input="filtra:valor" value="${titan_html(self.texto)}">` +
      `<input type="checkbox" data-t-change="marca:marcada"${self.so ? " checked" : ""}>` +
      `<p>${titan_html(self.texto)} ${self.so} ${self.vezes}</p>`
    );
  }
}

test("o evento passa o valor do campo e a caixa marcada", () => {
  const raiz = pagina(FiltroInstancia.titan_titan_visao(FiltroInstancia.titan_novo()));
  const { instancia } = montar(raiz, FiltroInstancia, {});
  const campo = raiz.querySelectorAll("[data-t-input]")[0];
  const caixa = raiz.querySelectorAll("[data-t-change]")[0];
  const texto = () => raiz.lastChild.firstChild.nodeValue;
  const campoAntes = campo;
  campo.value = "café <x>";
  disparar(campo, "input");
  assert.deepEqual([instancia.texto, instancia.vezes], ["café <x>", 1]);
  assert.equal(texto(), "café <x> false 1");
  // O mesmo nó, com o que o usuário digitou.
  assert.equal(raiz.querySelectorAll("[data-t-input]")[0], campoAntes);
  assert.equal(campo.value, "café <x>");
  clicar(caixa);
  disparar(caixa, "change");
  assert.equal(instancia.so, true);
  assert.equal(texto(), "café <x> true 1");
  clicar(caixa);
  disparar(caixa, "change");
  assert.equal(instancia.so, false);
});

test("função que não existe e evento sem `data-t-*` não fazem nada", () => {
  const raiz = pagina(ContadorInstancia.titan_titan_visao(ContadorInstancia.titan_novo(props), ""));
  const { instancia } = montar(raiz, ContadorInstancia, props);
  const antes = raiz.innerHTML;
  clicar(botao(raiz, "sumida"));
  clicar(raiz.firstChild);
  disparar(botao(raiz, "soma"), "dblclick");
  assert.equal(instancia.n, 1);
  assert.equal(raiz.innerHTML, antes);
});

test("uma raiz dentro de outra: eventos e morph não atravessam", () => {
  const ilha = (n) => `<div ${RAIZ}="" data-props="{&quot;n&quot;:${n}}"><button data-t-click="soma">dentro</button></div>`;
  const raiz = pagina(ContadorInstancia.titan_titan_visao(ContadorInstancia.titan_novo(props), ilha(1)));
  const { instancia, desenha } = montar(raiz, ContadorInstancia, props, ilha(1));
  const interna = raiz.lastChild;
  interna.firstChild.appendChild(raiz.ownerDocument.createTextNode(" (montada)"));
  // O clique dentro da outra raiz é dela.
  clicar(interna.firstChild);
  assert.equal(instancia.n, 1);
  // Com as mesmas props, o morph não mexe no que a outra raiz desenhou.
  desenha();
  assert.equal(raiz.lastChild, interna);
  assert.equal(interna.firstChild.lastChild.nodeValue, " (montada)");
  // Com props novas, o nó é trocado (e se monta de novo).
  aplica(raiz, ContadorInstancia.titan_titan_visao(instancia, ilha(2)));
  assert.notEqual(raiz.lastChild, interna);
  assert.equal(raiz.lastChild.innerHTML, "<button data-t-click=\"soma\">dentro</button>");
});

test("morfa troca o nó quando muda a tag ou o tipo, e tira o que sobra", () => {
  const doc = new Documento();
  const raiz = doc.createElement("div");
  raiz.innerHTML = "<span>a</span>texto<b>x</b><i>y</i>";
  const molde = doc.createElement("template");
  molde.innerHTML = "<div>a</div><b>z</b>";
  morfa(raiz, molde.content);
  assert.equal(raiz.innerHTML, "<div>a</div><b>z</b>");
});

class OutraInstancia {
  static titan_novo(props) {
    return { texto: props.texto };
  }

  static titan_grita(self) {
    self.texto = self.texto.toUpperCase();
  }

  static titan_titan_visao(self) {
    return `<p class="outra">${titan_html(self.texto)}</p><button data-t-click="grita">!</button>`;
  }
}

test("trocar põe outro componente no lugar, com os mesmos ouvintes", () => {
  const raiz = pagina(ContadorInstancia.titan_titan_visao(ContadorInstancia.titan_novo(props), ""));
  const tela = montar(raiz, ContadorInstancia, props);
  tela.trocar(OutraInstancia, { texto: "oi <b>" });
  assert.equal(raiz.innerHTML, "<p class=\"outra\">oi &lt;b&gt;</p><button data-t-click=\"grita\">!</button>");
  clicar(botao(raiz, "grita"));
  assert.equal(tela.instancia.texto, "OI <B>");
  assert.equal(raiz.firstChild.firstChild.nodeValue, "OI <B>");
  // A função do componente anterior não existe no novo.
  assert.equal(botao(raiz, "soma"), undefined);
});

test("um template que é um documento inteiro troca o <body> e o título", async () => {
  const { DOMParser } = await import("../oraculo/render/dom.js");
  globalThis.DOMParser = DOMParser;
  try {
    const doc = new DOMParser().parseFromString(
      "<!doctype html><html><head><title>Um</title><script type=\"module\" src=\"/x.js\"></script></head>" +
        "<body class=\"a\"><nav>menu</nav><main>um</main></body></html>",
    );
    const nav = doc.body.firstChild;
    class DocInstancia {
      static titan_novo(p) {
        return { ...p };
      }

      static titan_titan_visao(self) {
        return `<!DOCTYPE html><html><head><title>${self.titulo}</title></head><body class="${self.classe}"><nav>menu</nav><main>${self.conteudo}</main></body></html>`;
      }
    }
    const tela = montar(doc.body, DocInstancia, { titulo: "Um", classe: "a", conteudo: "um" });
    assert.equal(doc.body.firstChild, nav);
    tela.trocar(DocInstancia, { titulo: "Dois", classe: "b", conteudo: "dois" });
    assert.equal(doc.title, "Dois");
    assert.equal(doc.body.getAttribute("class"), "b");
    assert.ok(doc.body.hasAttribute(RAIZ));
    // O layout é o mesmo: o `<nav>` é o mesmo nó; o `<script>` do head fica.
    assert.equal(doc.body.firstChild, nav);
    assert.equal(doc.body.innerHTML, "<nav>menu</nav><main>dois</main>");
    assert.ok(doc.innerHTML.includes("<script type=\"module\" src=\"/x.js\"></script>"));
  } finally {
    delete globalThis.DOMParser;
  }
});
