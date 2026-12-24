// O runtime das telas (Titan Web, T139).
//
// A página de uma rota `como tela` chega desenhada pelo servidor, com o
// envelope da tela no `<head>` (`#titan-tela`: o módulo, o componente e as
// props) e este módulo. Ele:
//
// 1. importa o módulo do componente, lê as props com o `props.js` (as mesmas
//    classes do Rust) e monta o componente por cima do `<body>`, sem trocar
//    nenhum nó: o render é o mesmo código nos dois alvos;
// 2. intercepta a navegação para a mesma origem (a Navigation API, onde
//    houver; o clique em `<a>` e o `popstate`, onde não), pede a próxima
//    página com `Accept: application/vnd.titan.props+json` e:
//    - se ela é uma tela, recebe o envelope, importa o módulo e troca o
//      componente, dentro de uma View Transition quando o navegador tem;
//    - se não é (o servidor responde `204`, ou outra coisa), carrega a
//      página inteira, como um link comum.
//
// Um link com `data-titan-recarga`, com `target` ou `download`, ou para
// outra origem, segue como no HTML.

import { abrir, montar } from "./componente.js";

export { abrir };

export const TIPO_PROPS = "application/vnd.titan.props+json";

/**
 * O link que o runtime leva para a próxima tela, ou `null` se o clique é
 * do navegador (outra aba, outra origem, download, âncora na mesma página).
 */
export function destinoDoClique(evento, local) {
  if (evento.defaultPrevented || evento.button !== 0) return null;
  if (evento.metaKey || evento.ctrlKey || evento.shiftKey || evento.altKey) return null;
  const a = evento.target?.closest?.("a[href]");
  if (!a || a.hasAttribute("download") || a.hasAttribute("data-titan-recarga")) return null;
  const alvo = a.getAttribute("target");
  if (alvo && alvo !== "_self") return null;
  const url = new URL(a.getAttribute("href"), local.href);
  if (url.origin !== local.origin) return null;
  if (url.pathname === local.pathname && url.search === local.search && url.hash) return null;
  return url;
}

/**
 * Pede a página `url` como tela. Devolve `{ envelope, url }` se for uma
 * tela, ou `{ completa: url }` se o navegador deve carregá-la inteira.
 */
export async function buscar(url, sinal) {
  const resposta = await fetch(url, {
    headers: { Accept: TIPO_PROPS },
    credentials: "same-origin",
    signal: sinal,
  });
  const final = resposta.redirected ? resposta.url : String(url);
  const tipo = resposta.headers.get("content-type") ?? "";
  if (resposta.status !== 200 || !tipo.startsWith(TIPO_PROPS)) return { completa: final };
  return { envelope: await resposta.json(), url: final };
}

async function iniciar() {
  const dados = document.getElementById("titan-tela");
  if (!dados) return;
  const primeira = await abrir(JSON.parse(dados.textContent));
  const tela = montar(document.body, primeira.Instancia, primeira.props);
  // A tela montou: os testes (e o CSS) podem esperar por isto.
  document.documentElement.setAttribute("data-titan-tela", "");

  const mostrar = async (envelope) => {
    const { Instancia, props } = await abrir(envelope);
    const troca = () => tela.trocar(Instancia, props);
    if (document.startViewTransition) {
      const transicao = document.startViewTransition(troca);
      // Outra navegação antes do fim pula esta transição: `ready` (e
      // `finished`, se a troca falhar) rejeita com "Transition was
      // skipped". Só a animação foi pulada; a troca vale, e o erro dela
      // aparece no `await` abaixo.
      transicao.ready.catch(() => {});
      transicao.finished.catch(() => {});
      await transicao.updateCallbackDone;
    } else {
      troca();
    }
    // A nova tela tem ilha: o `<script>` do `ilha.js` veio dentro do HTML
    // lido pelo `DOMParser`, e o navegador nunca executa um script que
    // chega assim. Quem carrega o runtime das ilhas é a tela.
    if (document.querySelector("titan-ilha")) {
      import("./ilha.js").catch((erro) => console.error("titan: o runtime das ilhas não carregou:", erro));
    }
  };

  if (globalThis.navigation?.addEventListener) {
    // A URL que deve ser carregada inteira: a próxima navegação para ela
    // passa direto.
    let completa = null;
    navigation.addEventListener("navigate", (evento) => {
      const destino = new URL(evento.destination.url);
      if (completa === destino.href) {
        completa = null;
        return;
      }
      if (!evento.canIntercept || evento.hashChange || evento.downloadRequest || evento.formData) return;
      if (destino.origin !== location.origin || evento.navigationType === "reload") return;
      if (evento.sourceElement?.closest?.("[data-titan-recarga]")) return;
      evento.intercept({
        async handler() {
          const r = await buscar(destino.href, evento.signal);
          if (r.completa) {
            completa = new URL(r.completa, location.href).href;
            location.replace(r.completa);
            return;
          }
          await mostrar(r.envelope);
        },
      });
    });
    return;
  }

  // Sem a Navigation API: o clique nos links e o voltar/avançar.
  let vez = 0;
  const ir = async (url, empilha) => {
    const minha = ++vez;
    try {
      const r = await buscar(url);
      if (minha !== vez) return;
      if (r.completa) {
        if (empilha) location.assign(r.completa);
        else location.reload();
        return;
      }
      if (empilha) history.pushState(null, "", r.url);
      await mostrar(r.envelope);
      if (empilha) scrollTo(0, 0);
    } catch {
      if (minha === vez) location.assign(url);
    }
  };
  document.addEventListener("click", (evento) => {
    const url = destinoDoClique(evento, location);
    if (!url) return;
    evento.preventDefault();
    ir(url.href, true);
  });
  addEventListener("popstate", () => ir(location.href, false));
}

if (globalThis.document) {
  iniciar().catch((erro) => console.error("titan: a tela não montou:", erro));
}
