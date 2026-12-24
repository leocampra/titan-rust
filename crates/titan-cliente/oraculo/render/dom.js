// Um DOM mínimo, para os testes do runtime em Node e o oráculo de render
// (T138). Fica fora de `test/`, porque o `node --test` roda como teste todo
// arquivo de lá.
//
// Tem só o que `js/componente.js` usa: nós com filhos e irmãos, atributos,
// `closest("[atributo]")`, eventos que sobem pela árvore, `<template>` com
// `content` e `innerHTML` nos dois sentidos, e as propriedades `value`,
// `checked` e `selected` dos campos, que se separam do atributo depois que
// o usuário (ou o código) mexe nelas.
//
// O parser cobre o HTML que os templates geram: tags sempre fechadas (menos
// as vazias), valores entre aspas, as entidades do `titan_html` e as
// numéricas. Não refaz as correções do parser do navegador (`<tbody>`
// implícito, `<p>` que fecha sozinho): isso é conferido no navegador de
// verdade, no Playwright (T144). A serialização é a do `innerHTML`.

const VAZIOS = new Set([
  "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr",
]);
const SO_TEXTO = new Set(["textarea", "title"]);
// Texto cru: sem entidades nem tags até o fechamento.
const CRU = new Set(["script", "style"]);

const ENTIDADES = { amp: "&", lt: "<", gt: ">", quot: "\"", apos: "'", nbsp: " " };

function decodifica(texto) {
  return texto.replace(/&(#x[0-9a-fA-F]+|#[0-9]+|[a-zA-Z]+);/g, (inteira, e) => {
    if (e[0] === "#") {
      const codigo = e[1] === "x" || e[1] === "X" ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10);
      return String.fromCodePoint(codigo);
    }
    return ENTIDADES[e] ?? inteira;
  });
}

const escapaTexto = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/ /g, "&nbsp;");
const escapaAtributo = (s) => s.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/ /g, "&nbsp;");

export class No {
  constructor(tipo, nome, dono) {
    this.nodeType = tipo;
    this.nodeName = nome;
    this.ownerDocument = dono;
    this.parentNode = null;
    this.childNodes = [];
  }

  get firstChild() {
    return this.childNodes[0] ?? null;
  }

  get lastChild() {
    return this.childNodes[this.childNodes.length - 1] ?? null;
  }

  get nextSibling() {
    const irmaos = this.parentNode?.childNodes;
    return irmaos ? (irmaos[irmaos.indexOf(this) + 1] ?? null) : null;
  }

  appendChild(no) {
    return this.insertBefore(no, null);
  }

  insertBefore(no, referencia) {
    if (no.nodeType === 11) {
      for (const filho of [...no.childNodes]) this.insertBefore(filho, referencia);
      return no;
    }
    if (no.parentNode) no.parentNode.removeChild(no);
    const i = referencia === null ? this.childNodes.length : this.childNodes.indexOf(referencia);
    if (i < 0) throw new Error("insertBefore: a referência não é filha deste nó");
    this.childNodes.splice(i, 0, no);
    no.parentNode = this;
    return no;
  }

  removeChild(no) {
    const i = this.childNodes.indexOf(no);
    if (i < 0) throw new Error("removeChild: o nó não é filho deste");
    this.childNodes.splice(i, 1);
    no.parentNode = null;
    return no;
  }

  replaceChild(novo, velho) {
    this.insertBefore(novo, velho);
    return this.removeChild(velho);
  }

  /** Todos os descendentes, em ordem de documento. */
  *descendentes() {
    for (const filho of this.childNodes) {
      yield filho;
      yield* filho.descendentes();
    }
  }

  get innerHTML() {
    return this.childNodes.map(serializa).join("");
  }

  set innerHTML(html) {
    for (const filho of [...this.childNodes]) this.removeChild(filho);
    analisa(html, this, this.ownerDocument);
  }
}

class Texto extends No {
  constructor(tipo, nome, dono, valor) {
    super(tipo, nome, dono);
    this.nodeValue = valor;
  }
}

/** Só seletores de presença de atributo, com a tag ou não: `[data-x]`, `a[href]`. */
function seletor(texto) {
  const m = /^([a-z0-9]*)\[([a-z0-9-]+)\]$/.exec(texto);
  if (!m) throw new Error(`o DOM mínimo não entende o seletor '${texto}'`);
  return { tag: m[1], atributo: m[2] };
}

export class Elemento extends No {
  constructor(nome, dono) {
    super(1, nome.toUpperCase(), dono);
    this.localName = nome;
    this.attributes = [];
    this.ouvintes = new Map();
  }

  getAttribute(nome) {
    return this.attributes.find((a) => a.name === nome)?.value ?? null;
  }

  hasAttribute(nome) {
    return this.attributes.some((a) => a.name === nome);
  }

  setAttribute(nome, valor) {
    nome = nome.toLowerCase();
    const atual = this.attributes.find((a) => a.name === nome);
    if (atual) atual.value = String(valor);
    else this.attributes.push({ name: nome, value: String(valor) });
  }

  removeAttribute(nome) {
    this.attributes = this.attributes.filter((a) => a.name !== nome);
  }

  matches(texto) {
    const { tag, atributo } = seletor(texto);
    return (!tag || this.localName === tag) && this.hasAttribute(atributo);
  }

  closest(seletor) {
    for (let no = this; no && no.nodeType === 1; no = no.parentNode) {
      if (no.matches(seletor)) return no;
    }
    return null;
  }

  querySelectorAll(texto) {
    return [...this.descendentes()].filter((n) => n.nodeType === 1 && n.matches(texto));
  }

  addEventListener(tipo, ouvinte) {
    if (!this.ouvintes.has(tipo)) this.ouvintes.set(tipo, []);
    this.ouvintes.get(tipo).push(ouvinte);
  }
}

/** `<input>`, `<option>`, `<textarea>`: a propriedade segue o atributo até ser escrita. */
class Campo extends Elemento {
  get value() {
    if (this.valorSujo !== undefined) return this.valorSujo;
    if (this.localName === "textarea") return this.childNodes.map((t) => t.nodeValue).join("");
    return this.getAttribute("value") ?? "";
  }

  set value(v) {
    this.valorSujo = String(v);
  }

  get checked() {
    return this.marcadoSujo ?? this.hasAttribute("checked");
  }

  set checked(v) {
    this.marcadoSujo = Boolean(v);
  }

  get selected() {
    return this.selecionadoSujo ?? this.hasAttribute("selected");
  }

  set selected(v) {
    this.selecionadoSujo = Boolean(v);
  }
}

class Molde extends Elemento {
  constructor(dono) {
    super("template", dono);
    this.content = new No(11, "#document-fragment", dono);
  }

  get innerHTML() {
    return this.content.innerHTML;
  }

  set innerHTML(html) {
    this.content.innerHTML = html;
  }
}

export class Documento extends No {
  constructor() {
    super(9, "#document", null);
    this.ownerDocument = this;
  }

  /** O `<body>`, se o documento tem um. */
  get body() {
    return [...this.descendentes()].find((n) => n.localName === "body") ?? null;
  }

  get title() {
    const t = [...this.descendentes()].find((n) => n.localName === "title");
    return t ? t.childNodes.map((x) => x.nodeValue).join("") : "";
  }

  set title(texto) {
    let t = [...this.descendentes()].find((n) => n.localName === "title");
    if (!t) {
      t = this.createElement("title");
      ([...this.descendentes()].find((n) => n.localName === "head") ?? this).appendChild(t);
    }
    for (const filho of [...t.childNodes]) t.removeChild(filho);
    t.appendChild(this.createTextNode(texto));
  }

  getElementById(id) {
    return [...this.descendentes()].find((n) => n.nodeType === 1 && n.getAttribute("id") === id) ?? null;
  }

  createElement(nome) {
    nome = nome.toLowerCase();
    if (nome === "template") return new Molde(this);
    if (nome === "input" || nome === "option" || nome === "textarea") return new Campo(nome, this);
    return new Elemento(nome, this);
  }

  createTextNode(texto) {
    return new Texto(3, "#text", this, texto);
  }

  createComment(texto) {
    return new Texto(8, "#comment", this, texto);
  }
}

function serializa(no) {
  switch (no.nodeType) {
    case 3:
      return CRU.has(no.parentNode?.localName) ? no.nodeValue : escapaTexto(no.nodeValue);
    case 8:
      return `<!--${no.nodeValue}-->`;
    case 1: {
      const atributos = no.attributes.map((a) => ` ${a.name}="${escapaAtributo(a.value)}"`).join("");
      if (VAZIOS.has(no.localName)) return `<${no.localName}${atributos}>`;
      return `<${no.localName}${atributos}>${no.innerHTML}</${no.localName}>`;
    }
    default:
      return no.innerHTML;
  }
}

/** Lê `html` e acrescenta os nós em `pai`. */
function analisa(html, pai, doc) {
  const pilha = [pai];
  const topo = () => pilha[pilha.length - 1];
  let i = 0;
  const texto = (fim) => {
    if (fim > i) topo().appendChild(doc.createTextNode(decodifica(html.slice(i, fim))));
    i = fim;
  };
  while (i < html.length) {
    const lt = html.indexOf("<", i);
    if (lt < 0) {
      texto(html.length);
      break;
    }
    const seguinte = html[lt + 1] ?? "";
    if (!/[a-zA-Z/!]/.test(seguinte)) {
      // `<` que não abre tag é texto.
      const proximo = html.indexOf("<", lt + 1);
      texto(proximo < 0 ? html.length : proximo);
      continue;
    }
    texto(lt);
    if (html.startsWith("<!--", i)) {
      const fim = html.indexOf("-->", i + 4);
      const ate = fim < 0 ? html.length : fim;
      topo().appendChild(doc.createComment(html.slice(i + 4, ate)));
      i = fim < 0 ? html.length : fim + 3;
      continue;
    }
    if (seguinte === "!") {
      // `<!doctype>` dentro de um fragmento é ignorado, como no navegador.
      const fim = html.indexOf(">", i);
      i = fim < 0 ? html.length : fim + 1;
      continue;
    }
    if (seguinte === "/") {
      const fim = html.indexOf(">", i);
      const nome = html.slice(i + 2, fim < 0 ? html.length : fim).trim().toLowerCase();
      i = fim < 0 ? html.length : fim + 1;
      const j = pilha.map((n) => n.localName).lastIndexOf(nome);
      if (j > 0) pilha.length = j;
      continue;
    }
    // Tag de abertura.
    const nomeM = /^<([a-zA-Z][a-zA-Z0-9-]*)/.exec(html.slice(i));
    const el = doc.createElement(nomeM[1]);
    i += nomeM[0].length;
    for (;;) {
      while (/\s/.test(html[i] ?? "")) i++;
      if (i >= html.length) break;
      if (html[i] === ">") {
        i++;
        break;
      }
      if (html.startsWith("/>", i)) {
        i += 2;
        break;
      }
      const atM = /^[^\s/>=]+/.exec(html.slice(i));
      const nome = atM[0];
      i += nome.length;
      let valor = "";
      if (html[i] === "=") {
        i++;
        const aspa = html[i];
        if (aspa === "\"" || aspa === "'") {
          const fim = html.indexOf(aspa, i + 1);
          valor = decodifica(html.slice(i + 1, fim));
          i = fim + 1;
        } else {
          const semAspas = /^[^\s>]*/.exec(html.slice(i))[0];
          valor = decodifica(semAspas);
          i += semAspas.length;
        }
      }
      // Atributo repetido: vale o primeiro, como no navegador.
      if (!el.hasAttribute(nome.toLowerCase())) el.setAttribute(nome, valor);
    }
    topo().appendChild(el);
    if (VAZIOS.has(el.localName)) continue;
    if (SO_TEXTO.has(el.localName) || CRU.has(el.localName)) {
      const fecha = html.toLowerCase().indexOf(`</${el.localName}`, i);
      const ate = fecha < 0 ? html.length : fecha;
      const conteudo = html.slice(i, ate);
      if (ate > i) el.appendChild(doc.createTextNode(CRU.has(el.localName) ? conteudo : decodifica(conteudo)));
      const fim = fecha < 0 ? html.length : html.indexOf(">", fecha);
      i = fim < 0 ? html.length : fim + 1;
      continue;
    }
    pilha.push(el);
  }
}

/** Dispara `tipo` em `alvo`, subindo até a raiz, como um evento que borbulha. */
export function disparar(alvo, tipo) {
  const evento = { type: tipo, target: alvo, bubbles: true };
  for (let no = alvo; no; no = no.parentNode) {
    for (const ouvinte of no.ouvintes?.get(tipo) ?? []) ouvinte(evento);
  }
  return evento;
}

/** Um clique de usuário: marca ou desmarca a caixa antes dos ouvintes. */
export function clicar(alvo) {
  if (alvo.localName === "input" && ["checkbox", "radio"].includes(alvo.getAttribute("type"))) {
    alvo.checked = alvo.getAttribute("type") === "radio" ? true : !alvo.checked;
  }
  return disparar(alvo, "click");
}

/** O HTML como o navegador o leria e escreveria de volta. */
export function normaliza(html) {
  const doc = new Documento();
  const molde = doc.createElement("template");
  molde.innerHTML = html;
  return molde.innerHTML;
}

/** O `DOMParser` do navegador, para documentos inteiros. */
export class DOMParser {
  parseFromString(html) {
    const doc = new Documento();
    analisa(html, doc, doc);
    return doc;
  }
}
