// T198: o sistema financeiro (examples/web/financas) num Chromium de verdade:
// a conta, as categorias, os gastos com recibo, a categoria que se escolhe
// sozinha e aprende, os ganhos e o painel. As capturas vão para `capturas/`.

import { expect, test } from "@playwright/test";
import { conta, prepara, vigia } from "./apoio.mjs";

// Cada teste é um cliente de outro endereço, como atrás do Traefik: o
// programa aceita 5 cadastros por hora de cada um.
let cliente = 0;
test.use({
  extraHTTPHeaders: async ({}, use, info) => {
    await use({ "x-forwarded-for": `10.1.${info.workerIndex}.${++cliente}` });
  },
});
test.beforeEach(async ({ page }) => prepara(page));

const botao = (page, name) => page.getByRole("button", { name, exact: true });
const erro = (page, campo) => page.locator(`#titan-erro-${campo}`);
const cartao = (page, name) => page.getByRole("region", { name });
const montada = (page) => expect(page.locator("html[data-titan-tela]")).toHaveCount(1);
/** O `R$ 1,00` tem um espaço que não quebra a linha. */
const reais = (texto) => new RegExp(texto.replace(/[$.]/g, "\\$&").replace(/ /g, "\\s"));

/** Um dia deste mês, ou de `meses` atrás, como o servidor o lê. */
function dia(numero, meses = 0) {
  const [ano, mes] = new Intl.DateTimeFormat("en-CA", { timeZone: "America/Sao_Paulo" }).format(new Date()).split("-");
  return new Date(Date.UTC(+ano, +mes - 1 - meses, numero)).toISOString().slice(0, 10);
}

async function cadastra(page, nome) {
  const pessoa = conta(nome);
  await page.goto("/cadastrar");
  await page.getByLabel("Nome").fill(nome);
  await page.getByLabel("E-mail").fill(pessoa.email);
  await page.getByLabel("Senha (pelo menos 12 caracteres)").fill(pessoa.senha);
  await botao(page, "Criar conta").click();
  await expect(page).toHaveURL(/\/painel$/);
  return pessoa;
}

async function sugeridas(page) {
  await page.goto("/categorias");
  await botao(page, "Criar as categorias sugeridas").click();
  await expect(page.locator("main .aviso")).toContainText("categorias criadas");
}

/** Lança direto, com a sessão da página e o token de um formulário. */
async function lanca(page, onde, itens) {
  await page.goto(`${onde}/novo`);
  const _csrf = await page.locator('main input[name="_csrf"]').first().inputValue();
  for (const item of itens) {
    const r = await page.request.post(onde, { form: { _csrf, ...item }, headers: { "x-titan-form": "1" } });
    expect(r.status(), await r.text()).toBeLessThan(400);
  }
}

test("do cadastro ao painel: o recibo, a categoria sozinha e a correção", async ({ page }) => {
  const v = vigia(page);
  await cadastra(page, "Ana");
  await expect(page.locator("main")).toContainText("Nenhum gasto em");
  await sugeridas(page);

  // O primeiro gasto, com a foto do recibo: a padaria é mercado pelas palavras.
  await page.goto("/gastos/novo");
  await expect(page.getByLabel("Dia")).toHaveAttribute("type", "date");
  await page.getByLabel("Lugar").fill("Padaria São João");
  await page.getByLabel("Valor (R$)").fill("18.90");
  await page.getByLabel("Recibo").setInputFiles("recibo.png");
  await botao(page, "Gravar").click();
  await expect(page.locator("main .aviso")).toHaveText(reais("R$ 18,90 em Mercado."));

  // O recibo abre, e é a foto enviada.
  const recibo = await page.request.get(await page.getByRole("link", { name: "Abrir o recibo" }).getAttribute("href"));
  expect(recibo.status()).toBe(200);
  expect(recibo.headers()["content-type"]).toBe("image/png");

  // A pessoa corrige, e o próximo no mesmo lugar já vai para a certa.
  await page.getByRole("link", { name: "Editar" }).click();
  await page.getByLabel("Categoria").selectOption({ label: "Restaurantes" });
  await botao(page, "Gravar").click();
  await expect(page.locator("main dl")).toContainText("Restaurantes");
  await expect(page.getByRole("link", { name: "Abrir o recibo" })).toBeVisible();
  await page.getByRole("link", { name: "Lançar outro" }).click();
  await page.getByLabel("Lugar").fill("padaria sao joao");
  await page.getByLabel("Valor (R$)").fill("7.10");
  await botao(page, "Gravar").click();
  await expect(page.locator("main .aviso")).toHaveText(reais("R$ 7,10 em Restaurantes."));

  await page.goto("/painel");
  await expect(cartao(page, "Onde você mais gasta").locator(".valor")).toHaveText(reais("R$ 26,00"));
  await expect(cartao(page, "Com que frequência").locator(".valor")).toHaveText("2×");
  await v.confere();
});

test("o que o formulário recusa, e o recibo que não é foto", async ({ page }) => {
  const v = vigia(page);
  await cadastra(page, "Rui");
  await page.goto("/gastos/novo");
  await page.waitForFunction(() => document.querySelector("form[data-titan-form]").noValidate === true);
  await botao(page, "Gravar").click();
  await expect(erro(page, "lugar")).not.toHaveText("");
  await page.getByLabel("Lugar").fill("Mercado");
  await page.getByLabel("Valor (R$)").fill("0");
  await botao(page, "Gravar").click();
  await expect(erro(page, "valor")).toContainText(/0[.,]01/);
  await page.getByLabel("Valor (R$)").fill("5");
  await page.getByLabel("Recibo").setInputFiles({ name: "recibo.png", mimeType: "image/png", buffer: Buffer.from("nada") });
  await botao(page, "Gravar").click();
  await expect(page).toHaveURL(/\/gastos\/novo$/);
  await expect(erro(page, "recibo")).toContainText(/PNG/i);
  await v.confere();
});

test("o painel de quem lança há meses", async ({ page }, info) => {
  const v = vigia(page);
  await cadastra(page, "Bia");
  await sugeridas(page);
  const ganhos = [];
  const gastos = [];
  for (let m = 0; m < 6; m++) {
    ganhos.push({ descricao: "Salário", valor: "4200.00", dia: dia(1, m) });
    if (m % 2 === 0) ganhos.push({ descricao: "Trabalho extra", valor: `${350 + m * 90}.00`, dia: dia(1, m) });
    const fixos = [
      ["Aluguel", 1450, 1], ["Conta de luz", 180 + m * 9, 1], ["Supermercado Avenida", 412.35 + m * 20, 1],
      ["Netflix", 55.9, 1], ["Farmácia Central", 88.4, 1],
    ];
    for (const [lugar, valor, d] of fixos) gastos.push({ lugar, valor: valor.toFixed(2), dia: dia(d, m) });
  }
  // Mês passado, inteiro: as idas à padaria, ao posto e o resto.
  for (const d of [2, 4, 6, 9, 11, 13, 16, 18, 20, 23, 25, 27]) gastos.push({ lugar: "Padaria da Esquina", valor: "14.50", dia: dia(d, 1) });
  for (const d of [3, 10, 17, 24]) gastos.push({ lugar: "Posto Avenida", valor: "160.00", dia: dia(d, 1) });
  for (const d of [7, 14, 21]) gastos.push({ lugar: "Pizzaria do Bairro", valor: "92.00", dia: dia(d, 1) });
  gastos.push({ lugar: "Cinema", valor: "64.00", dia: dia(15, 1) }, { lugar: "Escola de inglês", valor: "290.00", dia: dia(5, 1) });
  gastos.push({ lugar: "Loja sem pista nenhuma", valor: "129.90", dia: dia(19, 1) }, { lugar: "Quitanda da Rosa", valor: "35.00", dia: dia(8, 1) });
  await lanca(page, "/ganhos", ganhos);
  await lanca(page, "/gastos", gastos.map((g) => ({ ...g, categoria_id: "", descricao: "" })));

  await page.goto("/painel");
  await montada(page);
  // Trocar de mês não recarrega a página: a marca no `window` fica.
  await page.evaluate(() => (window.__mesma = true));
  await page.getByRole("link", { name: "Mês anterior" }).click();
  await expect(page).toHaveURL(new RegExp(`mes=${dia(1, 1)}`));
  const onde = cartao(page, "Onde você mais gasta");
  const frequencia = cartao(page, "Com que frequência");
  await expect(onde.locator(".nome").first()).toHaveText("Moradia");
  await expect(frequencia.locator(".nome").first()).toHaveText("Mercado");
  await expect(frequencia.locator(".valor").first()).toHaveText("13×");
  expect(await page.evaluate(() => window.__mesma)).toBe(true);

  // A barra maior enche o trilho, e as outras são proporcionais ao valor escrito
  // ao lado, na mesma escala em todas as linhas.
  const escala = async (onde) => {
    const linhas = await onde.locator("li").evaluateAll((todas) =>
      todas.map((li) => ({
        nome: li.querySelector(".nome").textContent,
        valor: Number(li.querySelector(".valor").textContent.replace(/[^\d,]/g, "").replace(",", ".")),
        largura: li.querySelector("svg rect").getBoundingClientRect().width,
        trilho: li.querySelector("svg").getBoundingClientRect().width,
      })));
    const maior = linhas[0];
    expect(maior.largura / maior.trilho).toBeCloseTo(1, 2);
    for (const l of linhas) {
      expect(Math.abs(l.largura - (maior.largura * l.valor) / maior.valor), `${l.nome}: ${JSON.stringify(l)}`).toBeLessThan(2);
    }
    // A última é a soma das que não couberam, e fica no fim mesmo que passe das outras.
    expect(linhas.pop().nome).toMatch(/^Outr[ao]s \(\d+\)$/);
    const valores = linhas.map((l) => l.valor);
    expect(valores).toEqual([...valores].sort((a, b) => b - a));
  };
  await escala(onde);
  await escala(frequencia);

  // Por lugar: a troca é do navegador, sem ida ao servidor.
  const pedidos = [];
  page.on("request", (r) => pedidos.push(r.url()));
  await botao(page, "Por lugar").click();
  await expect(botao(page, "Por lugar")).toHaveAttribute("aria-pressed", "true");
  await expect(botao(page, "Por categoria")).toHaveAttribute("aria-pressed", "false");
  await expect(onde.locator(".nome").first()).toHaveText("Aluguel");
  await expect(frequencia.locator(".nome").first()).toHaveText("Padaria da Esquina");
  await escala(onde);
  await escala(frequencia);
  expect(pedidos).toEqual([]);

  // Os detalhes, pelo ponteiro e pelo teclado.
  const primeira = frequencia.locator("li").first();
  await expect(primeira.locator(".dica")).toBeHidden();
  await primeira.hover();
  await expect(primeira.locator(".dica")).toBeVisible();
  await expect(primeira.locator(".dica")).toHaveText(/R\$\s174,00 em 12 gastos: \d+,\d% do mês, R\$\s14,50 em média/);
  const mes = cartao(page, "Ganhos e gastos, mês a mês");
  await mes.locator(".faixa").last().focus();
  await expect(mes.locator(".faixa").last().locator(".dica")).toBeVisible();
  await mes.getByText("Ver em tabela").click();
  await expect(mes.locator("tbody tr")).toHaveCount(6);
  await page.mouse.move(0, 0);
  await mes.getByText("Ver em tabela").click();
  await page.screenshot({ path: `capturas/${info.project.name}-lugar.png`, fullPage: true });

  // Da barra para os gastos dela.
  await botao(page, "Por categoria").click();
  await page.screenshot({ path: `capturas/${info.project.name}-claro.png`, fullPage: true });
  await page.emulateMedia({ colorScheme: "dark" });
  await page.screenshot({ path: `capturas/${info.project.name}-escuro.png`, fullPage: true });
  await page.emulateMedia({ colorScheme: "light" });
  await page.setViewportSize({ width: 375, height: 800 });
  // Nada passa da largura da tela: se passar, a falha diz o quê.
  const passam = () =>
    page.evaluate(() => {
      if (document.documentElement.scrollWidth <= innerWidth) return [];
      return [...document.querySelectorAll("body *")]
        .filter((e) => e.getBoundingClientRect().right > innerWidth + 0.5)
        .map((e) => `${e.tagName.toLowerCase()}.${e.className} até ${Math.round(e.getBoundingClientRect().right)}`);
    });
  expect(await passam()).toEqual([]);
  await page.screenshot({ path: `capturas/${info.project.name}-celular.png`, fullPage: true });
  // Nem no menor celular, com a tabela aberta e a dica de cada ponta à vista.
  await page.setViewportSize({ width: 320, height: 640 });
  await mes.getByText("Ver em tabela").click();
  expect(await passam()).toEqual([]);
  for (const faixa of await page.locator(".colunas .faixa").all()) {
    await faixa.focus();
    await expect(faixa.locator(".dica")).toBeVisible();
    expect(await passam()).toEqual([]);
  }
  await mes.getByText("Ver em tabela").click();
  await page.setViewportSize({ width: 1280, height: 800 });
  await onde.getByRole("link", { name: "Restaurantes" }).click();
  await expect(page.locator("main h1")).toContainText("Restaurantes");
  await expect(page.locator("main")).toContainText(reais("3 gastos, R$ 276,00"));
  await page.screenshot({ path: `capturas/${info.project.name}-gastos.png`, fullPage: true });
  await page.setViewportSize({ width: 320, height: 640 });
  expect(await passam()).toEqual([]);
  await page.setViewportSize({ width: 1280, height: 800 });
  const planilha = await page.request.get(await page.getByRole("link", { name: "Baixar a planilha" }).getAttribute("href"));
  expect((await planilha.text()).split("\r\n")).toHaveLength(4);
  await v.confere();
});

test("sem JavaScript o painel abre inteiro, e o gasto se lança", async ({ browser, page, baseURL }) => {
  const pessoa = await cadastra(page, "Leo");
  const semJs = await browser.newContext({ javaScriptEnabled: false, baseURL });
  const p = await semJs.newPage();
  await p.goto("/painel");
  await p.getByLabel("E-mail").fill(pessoa.email);
  await p.getByLabel("Senha", { exact: true }).fill(pessoa.senha);
  await botao(p, "Entrar").click();
  await expect(p).toHaveURL(/\/painel$/);
  await p.getByRole("link", { name: "Novo gasto" }).click();
  await p.getByLabel("Lugar").fill("Feira");
  await p.getByLabel("Valor (R$)").fill("22");
  await botao(p, "Gravar").click();
  await expect(p.locator("main .aviso")).toContainText("Gravado sem categoria");
  await p.goto("/painel");
  await expect(cartao(p, "Onde você mais gasta")).toContainText("Sem categoria");
  await semJs.close();
});

test("cada pessoa só vê o que é dela", async ({ browser, page, baseURL }) => {
  await cadastra(page, "Eva");
  await lanca(page, "/gastos", [{ lugar: "Livraria", valor: "50.00", dia: dia(1), categoria_id: "", descricao: "" }]);
  await page.goto("/gastos");
  const endereco = await page.getByRole("link", { name: "Livraria" }).getAttribute("href");
  const outro = await browser.newContext({ baseURL });
  const p = await outro.newPage();
  expect((await p.goto(endereco)).url()).toMatch(/\/entrar\?volta=/);
  await cadastra(p, "Teo");
  expect((await p.goto(endereco)).status()).toBe(404);
  await expect(p.locator("main h1")).toHaveText("Página não encontrada");
  await p.goto("/gastos");
  await expect(p.locator("main")).toContainText("Nada por aqui ainda.");
  await outro.close();
});
