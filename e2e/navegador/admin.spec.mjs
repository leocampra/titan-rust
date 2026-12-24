// T186: a administração da loja num Chromium de verdade: quem tem a
// permissão muda o preço e as avaliações em `/admin` e troca a foto de um
// produto pelo formulário da loja. Só mexe no produto 2: os outros testes
// rodam ao mesmo tempo sobre o mesmo banco.

import { execFileSync } from "node:child_process";
import { crc32, deflateSync } from "node:zlib";
import { expect, test } from "@playwright/test";

import { doEmail, prepara, vigia } from "./apoio.mjs";

const DONA = "dona@loja.exemplo";
const botao = (page, nome) => page.getByRole("button", { name: nome, exact: true });

/** Um PNG de uma cor só. */
function png(largura, altura, cor) {
  const pedaco = (tipo, dados) => {
    const corpo = Buffer.concat([Buffer.from(tipo), dados]);
    const saida = Buffer.alloc(corpo.length + 8);
    saida.writeUInt32BE(dados.length, 0);
    corpo.copy(saida, 4);
    saida.writeUInt32BE(crc32(corpo), corpo.length + 4);
    return saida;
  };
  const cabeca = Buffer.alloc(13);
  cabeca.writeUInt32BE(largura, 0);
  cabeca.writeUInt32BE(altura, 4);
  cabeca.set([8, 2, 0, 0, 0], 8);
  const linha = Buffer.concat([Buffer.from([0]), ...Array(largura).fill(Buffer.from(cor))]);
  return Buffer.concat([
    Buffer.from("\x89PNG\r\n\x1a\n", "latin1"),
    pedaco("IHDR", cabeca),
    pedaco("IDAT", deflateSync(Buffer.concat(Array(altura).fill(linha)))),
    pedaco("IEND", Buffer.alloc(0)),
  ]);
}

test("quem administra muda o preço, as avaliações e a foto", async ({ page, browser }) => {
  test.setTimeout(60_000);
  await prepara(page);
  const v = vigia(page, /status of (422|403)/);

  // Sem login, o admin manda entrar; com a conta sem a permissão, é 403, com
  // a página de erro da loja.
  await page.goto("/admin");
  await expect(page).toHaveURL(/\/entrar\?volta=%2Fadmin$/);
  await page.goto("/cadastrar");
  await page.getByLabel("Nome").fill("Dona");
  await page.getByLabel("E-mail").fill(DONA);
  await page.getByLabel("Senha (pelo menos 12 caracteres)").fill("correta cavalo bateria");
  await botao(page, "Criar conta").click();
  await expect(page.locator(".aviso")).toHaveText("Conta criada. Olá, Dona.");
  for (const caminho of ["/admin", "/admin/produto", "/fotos/2/trocar"]) {
    expect((await page.goto(caminho)).status()).toBe(403);
    await expect(page).toHaveTitle("Acesso negado · Loja Titan");
  }
  await page.goto("/p/2");
  await expect(page.getByRole("link", { name: "Trocar a foto" })).toHaveCount(0);

  // As sementes dão a permissão a quem confirmou o e-mail: antes, nada.
  // (O binário da loja é o mesmo do servidor; o banco, pelo caminho daqui.)
  const env = {
    TITAN_BANCO_URL: "sqlite:///e2e/loja.db",
    TITAN_ARQUIVOS: "disco:/e2e/arquivos",
    TITAN_SMTP_URL: "log:",
    TITAN_SEGREDO: "s".repeat(40),
  };
  const semeia = () => execFileSync("./loja", ["semear"], { env });
  semeia();
  expect((await page.goto("/admin")).status()).toBe(403);
  await page.goto(await doEmail(DONA, "/confirmar"));
  await botao(page, "Confirmar que este e-mail é meu").click();
  await expect(page).not.toHaveURL(/confirmar/);
  semeia();

  // O preço, pela administração: o erro da regra e o valor certo.
  expect((await page.goto("/admin")).status()).toBe(200);
  await page.getByRole("navigation", { name: "Modelos" }).getByRole("link", { name: "Produto" }).click();
  await page.getByLabel("Busca").fill("chá");
  await botao(page, "Filtrar").click();
  await expect(page.locator("tbody tr")).toHaveCount(1);
  await page.locator("tbody a").click();
  await expect(page.locator("main h1")).toHaveText("Chá verde");
  // (O admin é só HTML: quem barra o -1 é a validação do navegador, pelos
  // atributos que saíram das regras; o nome repetido, só o servidor sabe.)
  await page.getByLabel("Centavos").fill("-1");
  await botao(page, "Gravar").click();
  await expect(page.locator("#campo-centavos:invalid")).toHaveCount(1);
  await page.getByLabel("Centavos").fill("1999");
  await page.getByLabel("Nome").fill("Café especial");
  await botao(page, "Gravar").click();
  await expect(page.locator("#titan-erro-nome")).toHaveText("já existe outro registro com este valor");
  await expect(page.getByLabel("Centavos")).toHaveValue("1999");
  await page.getByLabel("Nome").fill("Chá verde");
  await botao(page, "Gravar").click();
  await expect(page.getByRole("status")).toHaveText("Alterações gravadas.");
  await page.goto("/p/2");
  await expect(page.locator("section.detalhe .preco")).toHaveText("R$ 19,99");

  // Uma avaliação criada e excluída pela administração.
  await page.getByRole("link", { name: "Administração" }).click();
  await page.getByRole("listitem").filter({ hasText: "Avaliação" }).getByRole("link", { name: "Novo" }).click();
  await page.getByLabel("Produto").fill("2");
  await page.getByLabel("Nome").fill("Loja");
  await page.getByLabel("Nota").fill("5");
  await page.getByLabel("Comentario").fill("Chegou a colheita nova.");
  await botao(page, "Criar").click();
  await expect(page.getByRole("status")).toContainText("criado");
  const avaliacao = page.url();
  await page.goto("/p/2");
  await expect(page.locator("article.avaliacao", { hasText: "Chegou a colheita nova." })).toHaveCount(1);
  await page.goto(avaliacao);
  await page.getByText("Excluir", { exact: true }).click();
  await botao(page, "Excluir de vez").click();
  await expect(page).toHaveURL(/\/admin\/avaliacao$/);
  await page.goto("/p/2");
  await expect(page.locator("article.avaliacao", { hasText: "Chegou a colheita nova." })).toHaveCount(0);

  // A foto: um HTML com nome de PNG não sai do navegador; o PNG vai, e a
  // página e o cartão o mostram.
  const posts = [];
  page.on("request", (r) => r.method() === "POST" && posts.push(r.url()));
  await page.getByRole("link", { name: "Trocar a foto" }).click();
  await expect(page.locator("main h1")).toHaveText("Foto de Chá verde");
  await page.waitForFunction(() => document.querySelector("form[data-titan-form]").noValidate === true);
  const campo = page.getByLabel("PNG, JPEG ou WebP, até 5 MB");
  await campo.setInputFiles({ name: "foto.png", mimeType: "image/png", buffer: Buffer.from("<script>alert(1)</script>") });
  await botao(page, "Enviar a foto").click();
  await expect(page.locator("#titan-erro-foto")).toHaveText("deve ser PNG, JPEG ou WebP");
  expect(posts).toEqual([]);
  await campo.setInputFiles({ name: "chá.png", mimeType: "image/png", buffer: png(40, 30, [40, 160, 90]) });
  await botao(page, "Enviar a foto").click();
  await expect(page).toHaveURL(/\/p\/2$/);
  await expect(page.locator(".aviso")).toHaveText("Foto trocada.");
  const foto = page.getByRole("img", { name: "Foto de Chá verde" });
  await expect.poll(() => foto.evaluate((i) => [i.naturalWidth, i.naturalHeight])).toEqual([40, 30]);

  // Outra foto no lugar: o endereço é o mesmo, e o navegador mostra a nova.
  await page.getByRole("link", { name: "Trocar a foto" }).click();
  await campo.setInputFiles({ name: "outra.png", mimeType: "image/png", buffer: png(20, 20, [160, 90, 40]) });
  await botao(page, "Enviar a foto").click();
  await expect(page.locator(".aviso")).toHaveText("Foto trocada.");
  await expect.poll(() => foto.evaluate((i) => [i.naturalWidth, i.naturalHeight])).toEqual([20, 20]);

  // Quem não entrou vê a foto, e não os atalhos.
  const visita = await (await browser.newContext()).newPage();
  await visita.goto("/");
  const cartao = visita.locator(".cartao", { hasText: "Chá verde" });
  await expect.poll(() => cartao.locator("img").evaluate((i) => i.naturalWidth)).toBe(20);
  const servida = await visita.request.get("/fotos/2");
  expect(servida.headers()["content-type"]).toBe("image/png");
  expect(servida.headers()["x-content-type-options"]).toBe("nosniff");
  await visita.goto("/p/2");
  await expect(visita.getByRole("img", { name: "Foto de Chá verde" })).toBeVisible();
  await expect(visita.getByRole("link", { name: "Trocar a foto" })).toHaveCount(0);
  await visita.context().close();
  await v.confere();
});
