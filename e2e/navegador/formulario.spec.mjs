// T164 e T168: o formulário de avaliação da loja num Chromium de verdade.
//
// Com JavaScript, o `formulario.js` valida no navegador com as regras do
// record (as mesmas do servidor), mostra os erros nos `{@erro}` sem ir ao
// servidor, envia por `fetch` e mostra no mesmo formulário o erro que só o
// servidor sabe (422); se a rede falhar, cai no envio comum. Sem
// JavaScript, a validação nativa do HTML e a reexibição do servidor (PRG)
// fazem o mesmo. Nos dois, o sucesso volta ao detalhe com o aviso.
//
// Cada teste usa o seu produto, com nomes únicos: os testes rodam em
// paralelo sobre o mesmo banco.

import { expect, test } from "@playwright/test";

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    window.__violacoes = [];
    document.addEventListener("securitypolicyviolation", (e) => {
      window.__violacoes.push(`${e.violatedDirective} ${e.blockedURI}`);
    });
  });
});

/**
 * Junta os erros da página; `confere()` exige nenhum, nem violação de CSP.
 * O 422 do `fetch` aparece no console do Chromium como recurso que falhou:
 * é a resposta esperada, e não um erro da página (`esperado` acrescenta
 * outros casos assim).
 */
function vigia(page, esperado = /status of 422/) {
  const erros = [];
  page.on("pageerror", (e) => erros.push(`pageerror: ${e.message}`));
  page.on("console", (m) => {
    if (m.type() === "error" && !esperado.test(m.text())) erros.push(`console: ${m.text()}`);
  });
  return {
    async confere() {
      const violacoes = await page.evaluate(() => window.__violacoes ?? []);
      expect([...erros, ...violacoes.map((v) => `csp: ${v}`)]).toEqual([]);
    },
  };
}

/** Os POSTs que a página fez. */
function envios(page) {
  const lista = [];
  page.on("request", (r) => {
    if (r.method() === "POST") lista.push(r);
  });
  return lista;
}

const unico = (nome) => `${nome} ${Date.now().toString(36)}`;
const erro = (page, campo) => page.locator(`#titan-erro-${campo}`);
const enviar = (page) => page.getByRole("button", { name: "Enviar avaliação" }).click();

/** A página de avaliar com o `formulario.js` já rodando. */
async function abre(page, produto) {
  await page.goto(`/p/${produto}/avaliar`);
  await expect(page.locator("form[data-titan-form]")).toHaveCount(1);
  await page.waitForFunction(() => document.querySelector("form[data-titan-form]").noValidate === true);
}

test("do detalhe ao formulário, e os erros no navegador sem ir ao servidor", async ({ page }) => {
  const v = vigia(page);
  const posts = envios(page);
  const pedidos = [];
  page.on("request", (r) => pedidos.push(new URL(r.url()).pathname));

  // A tela do detalhe leva à página SSR do formulário (recarga inteira).
  await page.goto("/p/6");
  await expect(page.locator("html[data-titan-tela]")).toHaveCount(1);
  await page.getByRole("link", { name: "Avaliar este produto" }).click();
  await expect(page).toHaveURL(/\/p\/6\/avaliar$/);
  await expect(page.locator("main h1")).toHaveText("Avaliar Lápis 6B");
  await page.waitForFunction(() => document.querySelector("form[data-titan-form]").noValidate === true);
  expect(pedidos.some((p) => /^\/_titan\/titan\/formulario\.[0-9a-f]{10}\.js$/.test(p))).toBe(true);

  // Tudo vazio: as mensagens do servidor, no lugar de cada `{@erro}`, todas de
  // uma vez (a nota que não veio não esconde o nome vazio), e o foco no
  // primeiro campo da página com erro.
  await enviar(page);
  await expect(erro(page, "nota")).toHaveText("obrigatório");
  await expect(erro(page, "nome")).toHaveText(/caracteres/);
  await expect(page.getByLabel("Nota, de 1 a 5")).toHaveAttribute("aria-invalid", "true");
  await expect(page.getByLabel("Seu nome")).toBeFocused();

  // Agora as regras: o nome vazio e a nota fora da faixa.
  await page.getByLabel("Nota, de 1 a 5").fill("9");
  await enviar(page);
  await expect(erro(page, "nome")).toHaveText(/caracteres/);
  await expect(erro(page, "nota")).toHaveText("deve ser no máximo 5");
  await expect(page.getByLabel("Seu nome")).toHaveAttribute("aria-invalid", "true");
  await expect(page.getByLabel("Seu nome")).toHaveAttribute("aria-describedby", "titan-erro-nome");
  await expect(page.getByLabel("Seu nome")).toBeFocused();
  await expect(erro(page, "comentario")).toHaveText("");

  // Com o nome, só a nota fica com erro.
  await page.getByLabel("Seu nome").fill(unico("Caio"));
  await enviar(page);
  await expect(erro(page, "nota")).toHaveText("deve ser no máximo 5");
  await expect(erro(page, "nome")).toHaveText("");
  await expect(page.getByLabel("Seu nome")).not.toHaveAttribute("aria-invalid", "true");
  await expect(page.getByLabel("Nota, de 1 a 5")).toBeFocused();
  expect(posts).toHaveLength(0);
  // O `<span>` do erro tem a classe de escopo do componente: o CSS da
  // página vale nele.
  expect(await erro(page, "nota").evaluate((el) => getComputedStyle(el).color)).toBe("rgb(179, 38, 30)");
  expect(await erro(page, "nome").evaluate((el) => getComputedStyle(el).display)).toBe("none");
  await v.confere();
});

test("com JavaScript, o envio vai por fetch e o sucesso volta ao detalhe com o aviso", async ({ page }) => {
  const v = vigia(page);
  const posts = envios(page);
  const nome = unico("Lia");
  await abre(page, 6);
  await page.getByLabel("Seu nome").fill(nome);
  await page.getByLabel("Nota, de 1 a 5").fill("4");
  await page.getByLabel("Comentário (opcional)").fill("Macio, como prometido.");
  await enviar(page);
  await expect(page).toHaveURL(/\/p\/6$/);
  await expect(page.locator(".aviso")).toHaveText(`Obrigado pela avaliação, ${nome}!`);
  await expect(page.locator("article.avaliacao", { hasText: nome })).toContainText("Macio, como prometido.");
  await expect(page.locator("article.avaliacao", { hasText: nome }).getByRole("img")).toHaveAttribute(
    "aria-label",
    "nota 4 de 5",
  );
  expect(posts).toHaveLength(1);
  expect(posts[0].headers()["x-titan-form"]).toBe("1");
  // O flash vale uma vez.
  await page.reload();
  await expect(page.locator(".aviso")).toHaveCount(0);
  await v.confere();
});

test("com JavaScript, o erro que só o servidor sabe aparece no mesmo formulário", async ({ page }) => {
  const v = vigia(page);
  const nome = unico("Rui");
  await abre(page, 3);
  await page.getByLabel("Seu nome").fill(nome);
  await page.getByLabel("Nota, de 1 a 5").fill("5");
  await enviar(page);
  await expect(page.locator(".aviso")).toHaveText(`Obrigado pela avaliação, ${nome}!`);

  // O mesmo nome de novo: o 422 do controlador, sem recarregar a página.
  await abre(page, 3);
  await page.evaluate(() => {
    window.__marca = "a mesma página";
  });
  await page.getByLabel("Seu nome").fill(nome);
  await page.getByLabel("Nota, de 1 a 5").fill("2");
  await page.getByLabel("Comentário (opcional)").fill("mudei de ideia");
  await enviar(page);
  await expect(erro(page, "nome")).toHaveText("você já avaliou este produto");
  await expect(page).toHaveURL(/\/p\/3\/avaliar$/);
  expect(await page.evaluate(() => window.__marca)).toBe("a mesma página");
  await expect(page.getByLabel("Comentário (opcional)")).toHaveValue("mudei de ideia");
  await expect(page.locator("form")).not.toHaveAttribute("aria-busy", "true");
  await v.confere();
});

test("se a rede falhar, o formulário cai no envio comum", async ({ page }) => {
  // O `fetch` abortado aparece no console como erro de rede: é o caso do
  // teste.
  const v = vigia(page, /ERR_INTERNET_DISCONNECTED/);
  const nome = unico("Téo");
  // Só o `fetch` do runtime falha; o envio comum do navegador passa.
  await page.route("**/p/1/avaliar", (route) =>
    route.request().method() === "POST" && route.request().headers()["x-titan-form"] === "1"
      ? route.abort("internetdisconnected")
      : route.continue(),
  );
  await abre(page, 1);
  await page.getByLabel("Seu nome").fill(nome);
  await page.getByLabel("Nota, de 1 a 5").fill("3");
  await enviar(page);
  await expect(page).toHaveURL(/\/p\/1$/);
  await expect(page.locator(".aviso")).toHaveText(`Obrigado pela avaliação, ${nome}!`);
  await v.confere();
});

test.describe("sem JavaScript", () => {
  test.use({ javaScriptEnabled: false });

  test("a validação do HTML, a reexibição do servidor e o sucesso com o aviso", async ({ page }) => {
    const posts = envios(page);
    const nome = unico("Duda");
    await page.goto("/p/2/avaliar");
    // Os atributos que o compilador escreveu a partir do record valem sem
    // JavaScript: a nota fora da faixa nem sai do navegador.
    await page.getByLabel("Seu nome").fill(nome);
    await page.getByLabel("Nota, de 1 a 5").fill("9");
    await enviar(page);
    await expect(page.locator("#nota:invalid")).toHaveCount(1);
    expect(posts).toHaveLength(0);

    // O envio válido: o 303 do controlador e o aviso no detalhe.
    await page.getByLabel("Nota, de 1 a 5").fill("5");
    await enviar(page);
    await expect(page).toHaveURL(/\/p\/2$/);
    await expect(page.locator(".aviso")).toHaveText(`Obrigado pela avaliação, ${nome}!`);
    await expect(page.locator("article.avaliacao", { hasText: nome })).toHaveCount(1);

    // O mesmo nome de novo: o servidor devolve a página com o erro e o que
    // foi enviado (o PRG), sem JavaScript nenhum.
    await page.getByRole("link", { name: "Avaliar este produto" }).click();
    await page.getByLabel("Seu nome").fill(nome);
    await page.getByLabel("Nota, de 1 a 5").fill("1");
    await page.getByLabel("Comentário (opcional)").fill("de novo <b>eu</b>");
    await enviar(page);
    await expect(page).toHaveURL(/\/p\/2\/avaliar$/);
    await expect(erro(page, "nome")).toHaveText("você já avaliou este produto");
    await expect(page.getByLabel("Seu nome")).toHaveAttribute("aria-invalid", "true");
    await expect(page.getByLabel("Seu nome")).toHaveValue(nome);
    await expect(page.getByLabel("Nota, de 1 a 5")).toHaveValue("1");
    await expect(page.getByLabel("Comentário (opcional)")).toHaveValue("de novo <b>eu</b>");
    // A reexibição vale uma vez.
    await page.reload();
    await expect(erro(page, "nome")).toHaveText("");
    await expect(page.getByLabel("Seu nome")).toHaveValue("");
  });
});
