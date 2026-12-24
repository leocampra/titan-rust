// T166: a página de erro da loja (`erro -> paginas.erro`) num Chromium de
// verdade: o endereço que não existe mostra a página na moldura, com o CSS
// e sem violação de CSP; a tela que navega para um produto que não existe
// cai na mesma página, carregada inteira.

import { expect, test } from "@playwright/test";

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    window.__violacoes = [];
    document.addEventListener("securitypolicyviolation", (e) => {
      window.__violacoes.push(`${e.violatedDirective} ${e.blockedURI}`);
    });
  });
});

/** Os erros da página, menos o 404 que o teste pede. */
function vigia(page) {
  const erros = [];
  page.on("pageerror", (e) => erros.push(`pageerror: ${e.message}`));
  page.on("console", (m) => {
    if (m.type() === "error" && !/status of 404/.test(m.text())) erros.push(`console: ${m.text()}`);
  });
  return {
    async confere() {
      const violacoes = await page.evaluate(() => window.__violacoes ?? []);
      expect([...erros, ...violacoes.map((v) => `csp: ${v}`)]).toEqual([]);
    },
  };
}

const TITULO = "Página não encontrada · Loja Titan";

test("o endereço que não existe mostra a página da loja, com o CSS", async ({ page }) => {
  const v = vigia(page);
  const resposta = await page.goto("/nao-existe");
  expect(resposta.status()).toBe(404);
  expect(resposta.headers()["content-type"]).toBe("text/html; charset=utf-8");
  await expect(page).toHaveTitle(TITULO);
  await expect(page.locator("main h1")).toHaveText("Página não encontrada");
  // O CSS com escopo da página chegou: o código sai em maiúsculas.
  const codigo = page.locator("main .codigo");
  await expect(codigo).toHaveText("Erro 404");
  await expect(codigo).toHaveCSS("text-transform", "uppercase");
  // A moldura é a mesma das outras páginas, e o link volta à loja.
  await expect(page.locator("header .marca")).toContainText("Loja Titan");
  await page.getByRole("link", { name: "Ver os produtos" }).click();
  await expect(page).toHaveTitle("Produtos · Loja Titan");
  await v.confere();
});

test("a tela que abre um produto que não existe carrega a página de erro", async ({ page }) => {
  const v = vigia(page);
  await page.goto("/");
  await expect(page.locator("html[data-titan-tela]")).toHaveCount(1);
  await page.evaluate(() => {
    const a = document.createElement("a");
    a.href = "/p/99";
    a.id = "sumido";
    a.textContent = "um produto que saiu do catálogo";
    document.querySelector("main").append(a);
  });
  await page.click("#sumido");
  await expect(page).toHaveTitle(TITULO);
  await expect(page).toHaveURL(/\/p\/99$/);
  await expect(page.locator("main h1")).toHaveText("Página não encontrada");
  await v.confere();
});
