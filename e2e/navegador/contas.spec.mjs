// T186: as contas da loja (`titan gerar autenticacao`) num Chromium de
// verdade: cadastrar, confirmar o e-mail, sair, entrar e voltar para onde
// ia, o "esqueci a senha" que tira os outros aparelhos, e o limite de
// tentativas. O e-mail vai pela fila ao log da loja (`TITAN_SMTP_URL=log:`),
// e o teste lê o link de lá.
//
// A loja aceita 5 cadastros por hora e 20 entradas a cada 5 minutos de um
// endereço: estes testes e os de `admin.spec.mjs` somam 4 e 13.

import { expect, test } from "@playwright/test";

import { conta, doEmail, prepara, vigia } from "./apoio.mjs";

test.beforeEach(({ page }) => prepara(page));

const botao = (page, nome) => page.getByRole("button", { name: nome, exact: true });
const erro = (page, campo) => page.locator(`#titan-erro-${campo}`);

async function entra(page, { email, senha }) {
  await page.getByLabel("E-mail").fill(email);
  await page.getByLabel("Senha", { exact: true }).fill(senha);
  await botao(page, "Entrar").click();
}

test("cadastrar, confirmar o e-mail, sair e entrar de volta para onde ia", async ({ page }) => {
  const v = vigia(page);
  const ana = conta("Ana");

  // Sem login, a conta manda para a entrada, com o caminho de volta.
  await page.goto("/conta");
  await expect(page).toHaveURL(/\/entrar\?volta=%2Fconta$/);
  await page.getByRole("link", { name: "Cadastre-se" }).click();
  await expect(page).toHaveTitle("Criar conta · Loja Titan");

  // T195: ver a senha, e o medidor, que não a julga pelo servidor.
  const senha = page.getByLabel("Senha (pelo menos 12 caracteres)");
  const ver = botao(page, "Ver a senha");
  const medidor = page.getByRole("meter", { name: "Força da senha" });
  await expect(medidor).toHaveJSProperty("value", 0);
  await senha.fill("aaaaaaaaaaaaaaaa");
  await expect(medidor).toHaveJSProperty("value", 1);
  await senha.fill("correta cavalo bateria");
  await expect(medidor).toHaveJSProperty("value", 4);
  await expect(senha).toHaveAttribute("type", "password");
  await ver.click();
  await expect(senha).toHaveAttribute("type", "text");
  await expect(ver).toHaveAttribute("aria-pressed", "true");
  await ver.click();
  await expect(senha).toHaveAttribute("type", "password");
  await ver.click();

  // A senha curta e o e-mail errado, no navegador, com o CSS da página.
  await page.waitForFunction(() => document.querySelector("form[data-titan-form]").noValidate === true);
  await page.getByLabel("Nome").fill("Ana");
  await page.getByLabel("E-mail").fill("ana");
  await page.getByLabel("Senha (pelo menos 12 caracteres)").fill("curta");
  await botao(page, "Criar conta").click();
  await expect(erro(page, "email")).not.toHaveText("");
  await expect(erro(page, "senha")).toHaveText(/caracteres/);
  // Enviar esconde a senha de novo.
  await expect(senha).toHaveAttribute("type", "password");
  await expect(erro(page, "senha")).toHaveCSS("color", "rgb(179, 38, 30)");
  await expect(page).toHaveURL(/\/cadastrar$/);

  await page.getByLabel("E-mail").fill(ana.email.toUpperCase());
  await page.getByLabel("Senha (pelo menos 12 caracteres)").fill(ana.senha);
  await botao(page, "Criar conta").click();
  await expect(page.locator("main h1")).toHaveText("Produtos");
  await expect(page.locator(".aviso")).toHaveText("Conta criada. Olá, Ana.");

  // O link do e-mail confirma por um botão: abrir não basta.
  await page.getByRole("link", { name: "Minha conta" }).click();
  await expect(page.locator("main")).toContainText(`Ana <${ana.email}>`);
  await expect(page.locator("main")).toContainText("O e-mail ainda não foi confirmado");
  await page.goto(await doEmail(ana.email, "/confirmar"));
  await botao(page, "Confirmar que este e-mail é meu").click();
  await expect(page).not.toHaveURL(/confirmar/);
  await page.goto("/conta");
  await expect(page.locator("main")).not.toContainText("O e-mail ainda não foi confirmado");

  // Quem entrou avalia com o nome já preenchido.
  await page.goto("/p/6/avaliar");
  await expect(page.getByLabel("Seu nome")).toHaveValue("Ana");

  await page.goto("/conta");
  await botao(page, "Sair").click();
  await expect(page.locator(".aviso")).toHaveText("Você saiu.");
  await page.goto("/p/6/avaliar");
  await expect(page.getByLabel("Seu nome")).toHaveValue("");

  // A senha errada diz o mesmo para quem tem e quem não tem conta; a certa
  // volta para a página que pediu a entrada.
  await page.goto("/conta");
  await page.waitForFunction(() => document.querySelector("form[data-titan-form]").noValidate === true);
  await entra(page, { ...ana, senha: "outra senha qualquer" });
  await expect(erro(page, "senha")).toHaveText("e-mail ou senha incorretos");
  await entra(page, ana);
  await expect(page).toHaveURL(/\/conta$/);
  await expect(page.locator("main .aviso")).toHaveText("Olá, Ana.");
  await v.confere();
});

test("esqueci a senha: o link troca a senha uma vez e tira os outros aparelhos", async ({ page, browser }) => {
  const v = vigia(page);
  const bia = conta("Bia");
  await page.goto("/cadastrar");
  await page.getByLabel("Nome").fill("Bia");
  await page.getByLabel("E-mail").fill(bia.email);
  await page.getByLabel("Senha (pelo menos 12 caracteres)").fill(bia.senha);
  await botao(page, "Criar conta").click();
  await expect(page.locator(".aviso")).toHaveText("Conta criada. Olá, Bia.");

  // Outro aparelho, sem sessão: pede o link e troca a senha.
  const outro = await (await browser.newContext()).newPage();
  await prepara(outro);
  const w = vigia(outro);
  await outro.goto("/entrar");
  await outro.getByRole("link", { name: "Esqueci a senha" }).click();
  await outro.getByLabel("E-mail da conta").fill(bia.email);
  await botao(outro, "Mandar o link").click();
  await expect(outro.locator(".aviso")).toContainText("Se há uma conta com este e-mail");
  const link = await doEmail(bia.email, "/redefinir");
  await outro.goto(link);
  await outro.getByLabel("Senha nova (pelo menos 12 caracteres)").fill("uma senha bem nova");
  await botao(outro, "Trocar a senha").click();
  await expect(outro).not.toHaveURL(/redefinir/);

  // A sessão do primeiro aparelho deixou de valer.
  await page.goto("/conta");
  await expect(page).toHaveURL(/\/entrar\?volta=%2Fconta$/);
  // O link vale uma vez.
  await outro.goto(link);
  await expect(outro.locator("main")).toContainText("Este link venceu ou já foi usado.");
  // A senha de antes não entra; a nova, sim.
  await page.waitForFunction(() => document.querySelector("form[data-titan-form]").noValidate === true);
  await entra(page, bia);
  await expect(erro(page, "senha")).toHaveText("e-mail ou senha incorretos");
  await entra(page, { ...bia, senha: "uma senha bem nova" });
  await expect(page).toHaveURL(/\/conta$/);
  await v.confere();
  await w.confere();
  await outro.context().close();
});

test("depois de 5 tentativas, a entrada pede para esperar", async ({ page }) => {
  const v = vigia(page);
  const ninguem = conta("ninguem");
  await page.goto("/entrar");
  await page.waitForFunction(() => document.querySelector("form[data-titan-form]").noValidate === true);
  for (let i = 0; i < 5; i++) {
    const resposta = page.waitForResponse((r) => r.request().method() === "POST");
    await entra(page, ninguem);
    expect((await resposta).status()).toBe(422);
    await expect(erro(page, "senha")).toHaveText("e-mail ou senha incorretos");
  }
  await entra(page, ninguem);
  await expect(erro(page, "email")).toHaveText("muitas tentativas; espere alguns minutos e tente de novo");
  await expect(erro(page, "senha")).toHaveText("");
  await v.confere();
});

// T195: a resposta que vira a página inteira continua com o formulário
// aprimorado: o módulo não roda de novo no documento reescrito.
test("a página que responde a um envio continua com o botão de ver a senha", async ({ page }) => {
  await page.route("**/entrar", async (rota) => {
    if (rota.request().method() !== "POST") return rota.continue();
    const pagina = await (await page.request.get("/entrar")).text();
    return rota.fulfill({ status: 429, contentType: "text/html; charset=utf-8", body: pagina.replace(">Entrar</h1>", ">Espere</h1>") });
  });
  await page.goto("/entrar");
  await entra(page, conta("ninguem"));
  await expect(page.locator("main h1")).toHaveText("Espere");
  await page.getByLabel("Senha", { exact: true }).fill("uma senha qualquer");
  await botao(page, "Ver a senha").click();
  await expect(page.getByLabel("Senha", { exact: true })).toHaveAttribute("type", "text");
  await page.getByLabel("E-mail").fill("ninguem@exemplo.com");
  const pedido = page.waitForRequest((r) => r.method() === "POST");
  await botao(page, "Entrar").click();
  expect((await pedido).headers()["x-titan-form"]).toBe("1");
});

test.describe("sem JavaScript", () => {
  test.use({ javaScriptEnabled: false });

  test("o cadastro, a saída e a entrada funcionam como HTML", async ({ page }) => {
    const caio = conta("Caio");
    await page.goto("/cadastrar");
    await page.getByLabel("Nome").fill("Caio");
    await page.getByLabel("E-mail").fill(caio.email);
    await page.getByLabel("Senha (pelo menos 12 caracteres)").fill(caio.senha);
    // O que só funciona com JavaScript não aparece.
    await expect(page.locator("[data-titan-mostra], [data-titan-forca]")).toHaveCount(2);
    await expect(page.locator("[data-titan-mostra]")).toBeHidden();
    await expect(page.locator("[data-titan-forca]")).toBeHidden();
    await botao(page, "Criar conta").click();
    await expect(page.locator(".aviso")).toHaveText("Conta criada. Olá, Caio.");
    await page.getByRole("link", { name: "Minha conta" }).click();
    await botao(page, "Sair").click();
    await expect(page.locator(".aviso")).toHaveText("Você saiu.");

    await page.getByRole("link", { name: "Minha conta" }).click();
    await entra(page, { ...caio, senha: "outra senha qualquer" });
    await expect(erro(page, "senha")).toHaveText("e-mail ou senha incorretos");
    // O e-mail volta preenchido; a senha, nunca.
    await expect(page.getByLabel("E-mail")).toHaveValue(caio.email);
    await expect(page.getByLabel("Senha", { exact: true })).toHaveValue("");
    await entra(page, caio);
    await expect(page).toHaveURL(/\/conta$/);
    await expect(page.locator("main")).toContainText(`Caio <${caio.email}>`);
  });
});
