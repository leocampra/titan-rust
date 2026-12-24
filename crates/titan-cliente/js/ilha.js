// As ilhas (Titan Web, T140).
//
// Numa página desenhada no servidor, `<Contador carregar="visivel" />` vira
//
//     <titan-ilha data-titan-raiz="" modulo="m.js" componente="Contador"
//                 carregar="visivel" data-props="{...}">HTML</titan-ilha>
//
// seguido do `<script type="module">` deste arquivo. Ele define o elemento
// `titan-ilha`, que monta o componente por cima do próprio HTML quando o
// gatilho dispara:
//
// - `imediato`: assim que o elemento entra na página;
// - `visivel`: quando aparece na tela (`IntersectionObserver`);
// - `ocioso`: quando o navegador fica sem trabalho (`requestIdleCallback`,
//   ou um `setTimeout` onde não houver);
// - `interacao`: no primeiro sinal de uso (ponteiro por cima, foco ou
//   toque), que costuma vir antes do clique.
//
// A ilha já é uma raiz (`data-titan-raiz`) desde o servidor: os eventos de
// dentro são dela, e o morph de uma tela que a contém não mexe nela
// enquanto as props forem as mesmas. Depois de montada, ela ganha
// `data-titan-montada` (antes disso, os botões ainda não respondem).
//
// Numa tela, o `<script>` acima só roda na carga inicial: a tela que chega
// pela navegação traz o HTML pelo `DOMParser`, que não executa scripts, e
// o `tela.js` importa este módulo quando a nova tela tem ilha.

import { abrir, montar } from "./componente.js";

const SINAIS_DE_USO = ["pointerover", "pointerdown", "focusin", "touchstart"];

/**
 * Chama `monta` (uma vez só) quando o `gatilho` disparar para `elemento`.
 * `ambiente` é o `globalThis` do navegador, trocável nos testes.
 */
export function aguardar(elemento, gatilho, monta, ambiente = globalThis) {
  let feito = false;
  const uma = () => {
    if (feito) return;
    feito = true;
    monta();
  };
  switch (gatilho) {
    case "visivel": {
      if (!ambiente.IntersectionObserver) return uma();
      const observador = new ambiente.IntersectionObserver((entradas) => {
        if (entradas.some((e) => e.isIntersecting)) {
          observador.disconnect();
          uma();
        }
      });
      observador.observe(elemento);
      return;
    }
    case "ocioso": {
      const quando = ambiente.requestIdleCallback ?? ((f) => ambiente.setTimeout(f, 200));
      quando(uma);
      return;
    }
    case "interacao":
      for (const sinal of SINAIS_DE_USO) {
        elemento.addEventListener(sinal, uma, { once: true, passive: true });
      }
      return;
    default:
      uma();
  }
}

/** Monta a ilha: importa o módulo, lê as props e monta por cima do HTML. */
export async function montarIlha(elemento, base) {
  const { Instancia, props } = await abrir(
    {
      modulo: elemento.getAttribute("modulo"),
      componente: elemento.getAttribute("componente"),
      props: JSON.parse(elemento.getAttribute("data-props")),
      idioma: globalThis.document?.querySelector?.('meta[name="titan-idioma"]')?.content,
    },
    base,
  );
  return montar(elemento, Instancia, props);
}

if (globalThis.customElements && globalThis.HTMLElement && !customElements.get("titan-ilha")) {
  customElements.define(
    "titan-ilha",
    class extends HTMLElement {
      connectedCallback() {
        if (this.titanAguardando) return;
        this.titanAguardando = true;
        aguardar(this, this.getAttribute("carregar"), () => {
          montarIlha(this)
            // Montou: os testes (e o CSS) podem esperar por isto.
            .then(() => this.setAttribute("data-titan-montada", ""))
            .catch((erro) => console.error("titan: a ilha não montou:", erro));
        });
      }
    },
  );
}
