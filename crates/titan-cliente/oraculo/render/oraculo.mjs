// O oráculo de render (T138): o HTML que o servidor desenha (o binário
// Rust) contra o que o runtime do navegador deixa no DOM.
//
//     node oraculo.mjs <dir com painel.js e titan/> <saída do ./render>
//
// Para cada semente, com as props de `painel.gera(s)`:
//   1. o render em JS dá o mesmo texto que o Rust;
//   2. `montar` por cima do HTML do servidor não troca nenhum nó;
//   3. `montar` por cima do HTML de outra semente (props diferentes) deixa
//      no DOM a página desta semente;
//   4. os cliques em `alterna` e em `marca` deixam no DOM as páginas que o
//      Rust desenhou depois dos mesmos eventos;
//   5. a propriedade `checked` das caixas segue o atributo, e `value` dos
//      campos também;
//   6. (T165) o valor digitado no filtro (`oninput`, `f(valor: string)`) e a
//      caixa marcada (`onchange`, `f(marcada: boolean)`) chegam à função, e
//      o DOM fica igual à página do Rust depois da mesma chamada.
// Sai com 1 na primeira diferença.

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

import { clicar, disparar, Documento, normaliza } from "./dom.js";

const [dir, saidaRust] = process.argv.slice(2);
const painel = await import(pathToFileURL(resolve(dir, "painel.js")));
const { montar } = await import(pathToFileURL(resolve(dir, "titan", "componente.js")));

// A saída é `== caso N`, a página, `== alterna`, a página, `== marca`, a
// página; cada página termina com a quebra de linha do `print`, que não é
// dela.
const casos = new Map();
const texto = readFileSync(saidaRust, "utf8");
const marcas = [...texto.matchAll(/^== (?:caso (\d+)|(alterna|marca|filtra|so))\n/gm)];
let atual;
marcas.forEach((m, k) => {
  const fim = k + 1 < marcas.length ? marcas[k + 1].index : texto.length;
  const pagina = texto.slice(m.index + m[0].length, fim).replace(/\n$/, "");
  if (m[1]) {
    atual = { servidor: pagina };
    casos.set(Number(m[1]), atual);
  } else {
    atual[m[2]] = pagina;
  }
});

let falhas = 0;
function confere(s, oque, obtido, esperado) {
  if (obtido === esperado) return;
  falhas++;
  console.error(`semente ${s}, ${oque}:\n  obtido:   ${JSON.stringify(obtido)}\n  esperado: ${JSON.stringify(esperado)}`);
  if (falhas >= 5) process.exit(1);
}

function raizCom(html) {
  const doc = new Documento();
  const raiz = doc.createElement("main");
  doc.appendChild(raiz);
  raiz.innerHTML = html;
  return raiz;
}

function camposSeguemAtributos(s, raiz) {
  for (const no of raiz.descendentes()) {
    if (no.localName !== "input") continue;
    if (no.getAttribute("type") === "checkbox") {
      confere(s, "checked da caixa", no.checked, no.hasAttribute("checked"));
    } else {
      confere(s, "value do campo", no.value, no.getAttribute("value") ?? "");
    }
  }
}

const botao = (raiz, f) => raiz.querySelectorAll("[data-t-click]").find((b) => b.getAttribute("data-t-click") === f);

let anterior = null;
for (const [s, caso] of casos) {
  const props = () => painel.titan_gera(s);
  const servidor = caso.servidor;
  confere(s, "render em JS", painel.titan_titan_render_painel(props(), ""), servidor);

  // 2. Por cima do HTML do servidor: nenhum nó trocado.
  const mesma = raizCom(servidor);
  const nos = [...mesma.descendentes()];
  montar(mesma, painel.PainelInstancia, props());
  confere(s, "montar por cima do mesmo HTML", mesma.innerHTML, normaliza(servidor));
  const depois = [...mesma.descendentes()];
  confere(s, "nós preservados", depois.length === nos.length && depois.every((n, i) => n === nos[i]), true);

  // 3 a 5. Por cima do HTML de outra semente, e depois os eventos.
  const raiz = raizCom(anterior ?? "<p>outra coisa</p>");
  montar(raiz, painel.PainelInstancia, props());
  confere(s, "montar por cima de outra página", raiz.innerHTML, normaliza(servidor));
  camposSeguemAtributos(s, raiz);
  clicar(botao(raiz, "alterna"));
  confere(s, "depois de alterna", raiz.innerHTML, normaliza(caso.alterna));
  camposSeguemAtributos(s, raiz);
  clicar(botao(raiz, "marca"));
  confere(s, "depois de marca", raiz.innerHTML, normaliza(caso.marca));
  camposSeguemAtributos(s, raiz);
  const campo = raiz.querySelectorAll("[data-t-input]")[0];
  campo.value = painel.titan_valor_do_filtro(s);
  disparar(campo, "input");
  confere(s, "depois de filtra", raiz.innerHTML, normaliza(caso.filtra));
  confere(s, "o campo do filtro é o mesmo nó", raiz.querySelectorAll("[data-t-input]")[0], campo);
  camposSeguemAtributos(s, raiz);
  const caixa = raiz.querySelectorAll("[data-t-change]")[0];
  clicar(caixa);
  disparar(caixa, "change");
  confere(s, "depois de so", raiz.innerHTML, normaliza(caso.so));
  camposSeguemAtributos(s, raiz);
  anterior = servidor;
}

if (casos.size === 0) {
  console.error("nenhum caso na saída do Rust");
  process.exit(1);
}
if (falhas > 0) process.exit(1);
console.log(`oráculo de render: ${casos.size} sementes, iguais nos dois alvos e no DOM`);
