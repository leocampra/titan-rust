// As aulas que dependem de JavaScript (20, 29 e 30), num navegador de verdade,
// e uma captura de cada página. Quem chama é o curso/conferir-no-ar.sh.
import assert from "node:assert/strict";
import { chromium } from "playwright";

const base = process.argv[2];
const navegador = await chromium.launch();
const contexto = await navegador.newContext({ baseURL: base, ignoreHTTPSErrors: true, locale: "pt-BR", viewport: { width: 1100, height: 760 } });
const p = await contexto.newPage();
const queixas = [];
p.on("console", (m) => { if (m.type() === "error") queixas.push(`${p.url()}: ${m.text()}`); });
p.on("pageerror", (e) => queixas.push(`${p.url()}: ${e}`));

const captura = (nome) => p.screenshot({ path: `capturas/${nome}.png`, fullPage: true });
async function mede(nome) {
  await captura(nome);
  await p.setViewportSize({ width: 390, height: 780 });
  const sobra = await p.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  assert.ok(sobra <= 0, `${nome}: a página passa ${sobra}px da largura do celular`);
  await captura(`${nome}-celular`);
  await p.setViewportSize({ width: 1100, height: 760 });
}

await p.goto("/");
await mede("1-inicio");

// Aula 30: a ilha.
await p.goto("/servicos/tela");
await p.getByRole("button", { name: "Mais parcelas" }).click();
await p.getByRole("button", { name: "Mais parcelas" }).click();
await p.getByText("3x de R$ 116,67").waitFor();
await mede("2-servico");

await p.goto("/ordens");
await mede("3-entrar");
await p.getByLabel("E-mail").fill("bia@loja.exemplo");
await p.getByLabel("Senha", { exact: true }).fill("a loja abre as nove");
await p.getByRole("button", { name: "Entrar" }).click();
await p.waitForURL("**/ordens");
await mede("4-ordens");

// Aula 20: os erros sem recarregar, e o que foi digitado continua lá.
await p.goto("/clientes/novo");
await p.evaluate(() => { window.mesma_pagina = true; });
await p.getByLabel("Telefone").fill("123");
await p.getByRole("button", { name: "Cadastrar" }).click();
await p.getByText("deve ter entre 8 e 20 caracteres").waitFor();
assert.equal(await p.evaluate(() => window.mesma_pagina), true, "a página recarregou");
await mede("5-novo-cliente");

// Aula 22: o valor com vírgula, digitado num campo numérico.
await p.goto("/ordens/novo?cliente=1");
await p.getByLabel("Aparelho").fill("Tablet");
await p.getByLabel("Defeito").fill("Não carrega");
await p.getByLabel("Valor").pressSequentially("99,90");
await mede("6-nova-ordem");
await p.getByRole("button", { name: "Abrir a ordem" }).click();
await p.waitForURL(/\/ordens\/\d+$/);
await p.getByText("R$ 99,90").waitFor();

await p.goto("/ordens/6");
await mede("7-ordem");

// Aula 29: a tela muda sem falar com o servidor.
await p.goto("/painel");
await p.locator("html[data-titan-tela]").waitFor();
const pedidos = [];
p.on("request", (r) => pedidos.push(r.url()));
await p.getByRole("button", { name: "Valor" }).click();
await p.locator("table").getByText(/^R\$\s\d/).first().waitFor();
assert.equal(await p.getByRole("button", { name: "Valor" }).getAttribute("aria-pressed"), "true");
assert.deepEqual(pedidos, []);
await mede("8-painel");

await p.goto("/pecas/novo");
await mede("9-peca");
// Aula 34: publicado, o sistema não mostra a documentação da API.
assert.equal((await contexto.request.get("/docs")).status(), 404);

assert.deepEqual(queixas, []);
await navegador.close();
console.log("no navegador: a ilha, a tela e o formulário certos, e nada passa da largura do celular");
