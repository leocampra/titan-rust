// O cliente dos componentes (Titan Web, T138).
//
// Um componente chega ao navegador já desenhado pelo servidor. `montar`
// cria a instância (o mesmo `XInstancia.titan_novo` do Rust, compilado para
// JS), liga os eventos `data-t-<evento>="funcao"` que o template gerou
// (`"funcao:valor"` passa o valor do campo, e `"funcao:marcada"`, a caixa
// marcada: T165) e,
// depois de cada evento, refaz o HTML com o mesmo `titan_visao` e o aplica
// no DOM só onde mudou (`morfa`). Não há DOM virtual: a comparação é entre
// o DOM de verdade e o HTML novo, lido num `<template>`.
//
// Como o render é o mesmo código nos dois alvos, a montagem não muda nada
// quando as props são as do servidor; o morph só corrige o que divergir.

import { le_props } from "./props.js";
import { define_idioma } from "./nucleo.js";

const EVENTOS = [
  "click", "dblclick", "input", "change", "keydown", "keyup",
  "focusin", "focusout", "pointerdown", "pointerup",
];

/** O atributo que marca a raiz de uma tela ou ilha montada. */
export const RAIZ = "data-titan-raiz";

/**
 * Monta a instância de `Instancia` (a classe `XInstancia`) sobre `raiz`,
 * com `props` (um objeto da classe `X`). Devolve a instância, uma função
 * que redesenha (para quem muda a instância por fora) e `trocar`, que põe
 * outro componente no lugar (a próxima tela) com os mesmos ouvintes.
 */
export function montar(raiz, Instancia, props, filhos = "") {
  const atual = { Instancia, instancia: Instancia.titan_novo(props), filhos };
  const desenha = () => aplica(raiz, atual.Instancia.titan_titan_visao(atual.instancia, atual.filhos));
  raiz.setAttribute(RAIZ, "");
  desenha();
  for (const tipo of EVENTOS) {
    raiz.addEventListener(tipo, (evento) => {
      const alvo = evento.target?.closest?.(`[data-t-${tipo}]`);
      // Um evento de dentro de outra ilha é dela, não desta.
      if (!alvo || alvo.closest(`[${RAIZ}]`) !== raiz) return;
      const [nome, argumento] = alvo.getAttribute(`data-t-${tipo}`).split(":");
      const metodo = atual.Instancia[`titan_${nome}`];
      if (typeof metodo !== "function") return;
      if (argumento === "valor") metodo(atual.instancia, String(alvo.value ?? ""));
      else if (argumento === "marcada") metodo(atual.instancia, alvo.checked === true);
      else metodo(atual.instancia);
      desenha();
    });
  }
  return {
    get instancia() {
      return atual.instancia;
    },
    desenha,
    trocar(NovaInstancia, novasProps, novosFilhos = "") {
      atual.Instancia = NovaInstancia;
      atual.instancia = NovaInstancia.titan_novo(novasProps);
      atual.filhos = novosFilhos;
      desenha();
    },
  };
}

// Só um nome de módulo gerado (`painel.js`): o envelope vem da mesma
// origem, mas nunca vira um caminho arbitrário de `import`.
const NOME_DE_MODULO = /^[A-Za-z_][A-Za-z0-9_]*\.js$/;

/**
 * Importa o módulo de uma tela ou ilha (`envelope.modulo`, ao lado de
 * `titan/`) e lê as props nas classes dele (`le_props`, do `props.js`).
 */
export async function abrir(envelope, base = import.meta.url) {
  if (!NOME_DE_MODULO.test(envelope.modulo)) {
    throw new Error(`módulo de tela inválido: ${envelope.modulo}`);
  }
  const modulo = await import(new URL(`../${envelope.modulo}`, base).href);
  const Props = modulo[envelope.componente];
  const Instancia = modulo[`${envelope.componente}Instancia`];
  if (typeof Props !== "function" || typeof Instancia !== "function") {
    throw new Error(`o módulo ${envelope.modulo} não tem o componente ${envelope.componente}`);
  }
  // T184: o servidor desenhou neste idioma, e o navegador segue nele.
  define_idioma(envelope.idioma);
  const props = le_props(["record", () => Props], envelope.props);
  return { Instancia, props };
}

// Um template que começa com `<!doctype` ou `<html` desenha o documento
// inteiro (o layout de uma tela): dele valem o `<body>` e o `<title>`.
const DOCUMENTO = /^\s*<(!doctype|html[\s>])/i;

/**
 * Lê `html` e aplica o resultado dentro de `raiz`. Um documento inteiro é
 * lido pelo `DOMParser`; o resto, num `<template>`.
 */
export function aplica(raiz, html) {
  const doc = raiz.ownerDocument;
  if (DOCUMENTO.test(html)) {
    const novo = new DOMParser().parseFromString(html, "text/html");
    if (novo.title !== doc.title) doc.title = novo.title;
    sincronizaAtributos(raiz, novo.body);
    morfa(raiz, novo.body);
    return;
  }
  const molde = doc.createElement("template");
  molde.innerHTML = html;
  morfa(raiz, molde.content);
}

const ELEMENTO = 1;
const TEXTO = 3;
const COMENTARIO = 8;

function mesmoTipo(a, b) {
  if (a.nodeType !== b.nodeType) return false;
  if (a.nodeType !== ELEMENTO) return true;
  return a.nodeName === b.nodeName && a.getAttribute("data-chave") === b.getAttribute("data-chave");
}

/**
 * Deixa os filhos de `atual` iguais aos de `novo`, reaproveitando os nós
 * que já existem na mesma posição (com o mesmo tipo e a mesma tag): um
 * campo com foco, ou com texto digitado, continua sendo o mesmo nó.
 */
export function morfa(atual, novo) {
  let a = atual.firstChild;
  let n = novo.firstChild;
  while (n) {
    const proximo = n.nextSibling;
    if (!a) {
      atual.appendChild(n);
    } else if (mesmoTipo(a, n)) {
      atualiza(a, n);
      a = a.nextSibling;
    } else {
      atual.insertBefore(n, a);
    }
    n = proximo;
  }
  while (a) {
    const proximo = a.nextSibling;
    atual.removeChild(a);
    a = proximo;
  }
}

function atualiza(a, n) {
  if (a.nodeType === TEXTO || a.nodeType === COMENTARIO) {
    if (a.nodeValue !== n.nodeValue) a.nodeValue = n.nodeValue;
    return;
  }
  // Outra tela ou ilha dentro desta: ela se cuida. Se as props mudaram, o
  // nó é trocado e se monta de novo.
  if (a.hasAttribute(RAIZ) || n.hasAttribute?.(RAIZ)) {
    if (a.getAttribute("data-props") !== n.getAttribute("data-props")) {
      a.parentNode.replaceChild(n, a);
    }
    return;
  }
  sincronizaAtributos(a, n);
  morfa(a, n);
}

// Os atributos que são só o valor inicial de uma propriedade do campo: o
// que aparece é a propriedade, que o usuário muda. Quando o template muda o
// atributo, a propriedade vai junto; quando não muda, fica o que o usuário
// fez (o texto digitado, a caixa marcada).
const PROPRIEDADES = { value: "value", checked: "checked", selected: "selected" };

function sincronizaAtributos(a, n) {
  const mudou = (nome, valor) => {
    const propriedade = PROPRIEDADES[nome];
    if (!propriedade || !(propriedade in a)) return;
    a[propriedade] = propriedade === "value" ? (valor ?? "") : valor !== null;
  };
  for (const { name } of [...a.attributes]) {
    if (name !== RAIZ && !n.hasAttribute(name)) {
      a.removeAttribute(name);
      mudou(name, null);
    }
  }
  for (const { name, value } of [...n.attributes]) {
    if (a.getAttribute(name) !== value) {
      a.setAttribute(name, value);
      mudou(name, value);
    }
  }
}
