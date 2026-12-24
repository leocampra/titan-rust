// T144: a loja de exemplo (examples/web/loja) num Chromium de verdade:
// telas que navegam sem recarregar (com voltar e avançar), a ilha que monta
// e responde (também quando chega pela navegação), o HTML do navegador igual
// ao do servidor, as páginas sem JavaScript, o CSS com escopo e nenhuma
// violação de CSP nem erro no console.

import { expect, test } from "@playwright/test";

const COM_HASH = /^\/_titan\/.+\.[0-9a-f]{10}\.(js|css)$/;

// As violações de CSP de cada documento, desde antes do primeiro script.
test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    window.__violacoes = [];
    document.addEventListener("securitypolicyviolation", (e) => {
      window.__violacoes.push(`${e.violatedDirective} ${e.blockedURI}`);
    });
  });
});

/** Junta os erros da página; `confere()` exige nenhum, nem violação de CSP. */
function vigia(page) {
  const erros = [];
  page.on("pageerror", (e) => erros.push(`pageerror: ${e.message}`));
  page.on("console", (m) => {
    if (m.type() === "error") erros.push(`console: ${m.text()}`);
  });
  return {
    async confere() {
      const violacoes = await page.evaluate(() => window.__violacoes ?? []);
      expect([...erros, ...violacoes.map((v) => `csp: ${v}`)]).toEqual([]);
    },
  };
}

const titulo = (page) => page.locator("main h1");
const montada = (page) => expect(page.locator("html[data-titan-tela]")).toHaveCount(1);

test("a tela monta, com os módulos pelo importmap e a CSP sem unsafe-inline", async ({ page }) => {
  const v = vigia(page);
  const pedidos = [];
  page.on("request", (r) => {
    const u = new URL(r.url());
    if (u.pathname.startsWith("/_titan/")) pedidos.push(u.pathname);
  });
  const resposta = await page.goto("/");
  expect(resposta.headers()["content-security-policy"]).toMatch(/script-src 'self' 'sha256-[A-Za-z0-9+/=]+';/);
  expect(resposta.headers()["content-security-policy"]).not.toContain("unsafe-inline");
  await montada(page);
  await expect(titulo(page)).toHaveText("Produtos");
  expect(await page.evaluate(() => HTMLScriptElement.supports("importmap"))).toBe(true);
  // Todo módulo e o CSS vieram pelo nome com hash: o importmap valeu.
  expect(pedidos.length).toBeGreaterThan(4);
  for (const p of pedidos) expect(p).toMatch(COM_HASH);
  expect(pedidos.some((p) => p.startsWith("/_titan/titan/componente."))).toBe(true);
  await v.confere();
});

test("navega entre as telas sem recarregar, com voltar e avançar", async ({ page }) => {
  const v = vigia(page);
  await page.goto("/");
  await montada(page);
  await page.evaluate(() => {
    window.__marca = "a mesma página";
  });
  await page.getByRole("link", { name: "Café especial" }).click();
  await expect(page).toHaveURL(/\/p\/1$/);
  await expect(titulo(page)).toHaveText("Café especial");
  await expect(page).toHaveTitle("Café especial · Loja Titan");
  expect(await page.evaluate(() => window.__marca)).toBe("a mesma página");

  await page.goBack();
  await expect(page).toHaveURL(/\/$/);
  await expect(titulo(page)).toHaveText("Produtos");
  await page.goForward();
  await expect(titulo(page)).toHaveText("Café especial");
  // Pela trilha, de volta à lista.
  await page.getByRole("link", { name: "Produtos" }).first().click();
  await expect(titulo(page)).toHaveText("Produtos");
  expect(await page.evaluate(() => window.__marca)).toBe("a mesma página");
  await v.confere();

  // `/sobre` não é tela: o servidor responde 204 ao pedido de props, e o
  // navegador carrega a página inteira.
  await page.getByRole("link", { name: "Sobre", exact: true }).click();
  await expect(titulo(page)).toHaveText("Sobre esta loja");
  await expect(page).toHaveURL(/\/sobre$/);
  expect(await page.evaluate(() => window.__marca)).toBeUndefined();
  await expect(page.locator("html[data-titan-tela]")).toHaveCount(0);
  await v.confere();
});

// Navegações seguidas, sem esperar a troca: cada uma pula a transição da
// anterior. A página não pode ter erro (antes da T156, a `ready` rejeitada
// da transição pulada aparecia como pageerror), e a última tela vale.
test("navegações seguidas pulam as transições sem erro", async ({ page }) => {
  const v = vigia(page);
  await page.goto("/");
  await montada(page);
  await page.evaluate(() => {
    window.__marca = "a mesma página";
  });
  await page.evaluate(async () => {
    for (const destino of ["/p/1", "/p/2", "/", "/p/3", "/p/4", "/", "/p/5"]) {
      // A navegação interrompida pela seguinte rejeita as suas promessas:
      // é do teste, e não da página.
      const { committed, finished } = navigation.navigate(destino);
      committed.catch(() => {});
      finished.catch(() => {});
      await new Promise((r) => setTimeout(r, 5));
    }
  });
  await expect(page).toHaveURL(/\/p\/5$/);
  await expect(titulo(page)).toHaveText("Caderno pontilhado");
  for (let i = 0; i < 4; i++) {
    await page.goBack();
    await page.goForward();
  }
  await expect(titulo(page)).toHaveText("Caderno pontilhado");
  // Uma pausa para uma rejeição atrasada aparecer.
  await page.waitForTimeout(300);
  expect(await page.evaluate(() => window.__marca)).toBe("a mesma página");
  await v.confere();
});

test("a ilha monta quando aparece e responde, também vinda da navegação", async ({ page }) => {
  const v = vigia(page);
  await page.goto("/p/4");
  const ilha = page.locator("titan-ilha");
  await expect(ilha).toHaveAttribute("data-titan-montada", "");
  await ilha.getByRole("button", { name: "Adicionar ao carrinho" }).click();
  await expect(ilha.locator(".quantidade")).toHaveText("1 no carrinho");
  await ilha.getByRole("button", { name: "Adicionar mais um" }).click();
  await expect(ilha.locator(".quantidade")).toHaveText("2 no carrinho");
  await ilha.getByRole("button", { name: "Remover um" }).click();
  await ilha.getByRole("button", { name: "Remover um" }).click();
  await expect(ilha.getByRole("button", { name: "Adicionar ao carrinho" })).toBeVisible();

  // Chegando pela navegação, a partir de uma tela sem ilha: o script da
  // ilha veio pelo DOMParser, e quem a carrega é a tela.
  await page.goto("/");
  await montada(page);
  await page.getByRole("link", { name: "Chá verde" }).click();
  await expect(titulo(page)).toHaveText("Chá verde");
  await expect(ilha).toHaveAttribute("data-titan-montada", "");
  await ilha.getByRole("button", { name: "Adicionar ao carrinho" }).click();
  await expect(ilha.locator(".quantidade")).toHaveText("1 no carrinho");
  // Outro produto: as props mudam, a ilha é outra e começa do zero.
  await page.getByRole("link", { name: "Café especial" }).click();
  await expect(titulo(page)).toHaveText("Café especial");
  await expect(ilha).toHaveAttribute("data-props", '{"produto":1}');
  await expect(ilha).toHaveAttribute("data-titan-montada", "");
  await expect(ilha.getByRole("button", { name: "Adicionar ao carrinho" })).toBeVisible();
  await v.confere();
});

// T165: a função do evento recebe a caixa marcada (`onchange`) e o texto do
// campo (`oninput`). Digitar letra por letra redesenha a ilha a cada tecla:
// o morph não pode trocar o campo nem mexer no cursor.
test("a ilha recebe a caixa marcada e o texto digitado", async ({ page }) => {
  const v = vigia(page);
  await page.goto("/p/3");
  const ilha = page.locator("titan-ilha");
  await expect(ilha).toHaveAttribute("data-titan-montada", "");
  await ilha.getByRole("button", { name: "Adicionar ao carrinho" }).click();
  await ilha.getByLabel("Embrulhar para presente").check();
  const bilhete = ilha.getByLabel("Bilhete");
  await expect(bilhete).toBeVisible();
  await bilhete.pressSequentially("Feliz aniversário, Ana!");
  await expect(bilhete).toHaveValue("Feliz aniversário, Ana!");
  await expect(ilha.locator(".previa")).toHaveText("“Feliz aniversário, Ana!”");
  // No meio do texto: o cursor fica onde estava.
  await bilhete.press("Home");
  await bilhete.pressSequentially("Oi! ");
  await expect(ilha.locator(".previa")).toHaveText("“Oi! Feliz aniversário, Ana!”");
  await bilhete.fill("");
  await expect(ilha.locator(".previa")).toHaveCount(0);
  await ilha.getByLabel("Embrulhar para presente").uncheck();
  await expect(bilhete).toHaveCount(0);
  await expect(ilha.locator(".quantidade")).toHaveText("1 no carrinho");
  await v.confere();
});

test("o HTML que o navegador desenha é o do servidor", async ({ page }) => {
  const v = vigia(page);
  await page.goto("/");
  await montada(page);
  await page.getByRole("link", { name: "Caderno pontilhado" }).click();
  await expect(titulo(page)).toHaveText("Caderno pontilhado");
  await expect(page.locator("titan-ilha")).toHaveAttribute("data-titan-montada", "");
  const doNavegador = await page.evaluate(() => document.body.innerHTML);
  const nome = await page.title();

  const nova = await page.context().newPage();
  await nova.goto("/p/5");
  await expect(nova.locator("titan-ilha")).toHaveAttribute("data-titan-montada", "");
  expect(await nova.evaluate(() => document.body.innerHTML)).toBe(doNavegador);
  expect(await nova.title()).toBe(nome);
  await v.confere();
});

test("o CSS de cada componente vale só nele", async ({ page }) => {
  const v = vigia(page);
  const estilo = (seletor, propriedade) =>
    page.locator(seletor).first().evaluate((el, p) => getComputedStyle(el)[p], propriedade);
  await page.goto("/");
  await montada(page);
  expect(await estilo(".grade", "display")).toBe("grid");
  expect(await estilo(".preco", "color")).toBe("rgb(11, 122, 62)");
  // O `h1 { margin: 0 }` do Detalhe vem depois no estilo.css e, sem
  // escopo, ganharia do `h1` do Inicio.
  expect(await estilo("main h1", "margin-bottom")).toBe("4px");
  // "Ver detalhes" é filho que o Inicio pôs no Cartao: vale o `.ver` do
  // Inicio, e não o `.cartao a { color: inherit }` do Cartao.
  expect(await estilo("a.ver", "color")).toBe("rgb(11, 92, 173)");
  expect(await estilo(".cartao h2 a", "color")).toBe("rgb(29, 29, 31)");
  expect(await estilo(".cartao h2", "font-size")).toBe("16.8px");

  await page.goto("/p/4");
  expect(await estilo("section.detalhe h1", "margin-bottom")).toBe("0px");
  expect(await estilo("main > h2", "font-size")).toBe("17.6px");
  expect(await estilo(".comprar", "display")).toBe("flex");
  expect(await estilo("button.principal", "background-color")).toBe("rgb(11, 92, 173)");
  await v.confere();
});

test.describe("sem JavaScript", () => {
  test.use({ javaScriptEnabled: false });

  test("as telas e a página SSR funcionam como HTML do servidor", async ({ page }) => {
    await page.goto("/");
    await expect(page.locator(".cartao")).toHaveCount(6);
    await page.getByRole("link", { name: "Coador de pano" }).click();
    await expect(page).toHaveURL(/\/p\/4$/);
    await expect(titulo(page)).toHaveText("Coador de pano");
    await expect(page.locator("section.detalhe .preco")).toHaveText("R$ 7,05");
    await expect(page.getByRole("button", { name: "Adicionar ao carrinho" })).toBeVisible();
    await expect(page.locator("html[data-titan-tela]")).toHaveCount(0);
    await expect(page.locator("titan-ilha[data-titan-montada]")).toHaveCount(0);
    await page.getByRole("link", { name: "Sobre", exact: true }).click();
    await expect(titulo(page)).toHaveText("Sobre esta loja");
  });
});

// T195: o `integrity` das páginas e do importmap. Quem troca o conteúdo no
// caminho aqui é o próprio teste; sem a troca, os mesmos módulos rodam nos
// testes de cima.
for (const [nome, pagina, arquivo, funcionou] of [
  ["do atributo", "/entrar", /\/_titan\/titan\/formulario\.[0-9a-f]{10}\.js$/, () => document.querySelector("form[data-titan-form]").noValidate],
  ["do importmap", "/p/4", /\/_titan\/carrinho\.[0-9a-f]{10}\.js$/, () => document.querySelector("titan-ilha").hasAttribute("data-titan-montada")],
]) {
  test(`um módulo trocado no caminho não roda: a integridade ${nome}`, async ({ page }) => {
    let trocados = 0;
    await page.route(arquivo, async (rota) => {
      const resposta = await rota.fetch();
      trocados++;
      await rota.fulfill({ response: resposta, body: `globalThis.trocado = true;\n${await resposta.text()}` });
    });
    const recusa = page.waitForEvent("console", (m) => m.type() === "error" && m.text().includes("integrity"));
    await page.goto(pagina);
    await page.locator("titan-ilha, form[data-titan-form]").first().scrollIntoViewIfNeeded();
    await recusa;
    expect(trocados).toBeGreaterThan(0);
    expect(await page.evaluate(() => globalThis.trocado)).toBeUndefined();
    expect(await page.evaluate(funcionou)).toBe(false);
  });
}
