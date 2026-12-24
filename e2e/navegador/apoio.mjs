// O que os testes das contas e do admin (T186) têm em comum.

import { readFileSync } from "node:fs";
import { expect } from "@playwright/test";

/** Guarda as violações de CSP do documento, desde antes do primeiro script. */
export async function prepara(page) {
  await page.addInitScript(() => {
    window.__violacoes = [];
    document.addEventListener("securitypolicyviolation", (e) => {
      window.__violacoes.push(`${e.violatedDirective} ${e.blockedURI}`);
    });
  });
}

/**
 * Junta os erros da página; `confere()` exige nenhum, nem violação de CSP. O
 * 422 do `fetch` de um formulário, e o que mais `esperado` disser, aparecem
 * no console do Chromium como recurso que falhou, e são a resposta certa.
 */
export function vigia(page, esperado = /status of 422/) {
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

/** Uma conta nova a cada chamada. */
export const conta = (nome) => ({
  nome,
  email: `${nome.toLowerCase()}.${Date.now().toString(36)}@loja.exemplo`,
  senha: "correta cavalo bateria",
});

/** O link de `caminho` no último e-mail que a loja mandou para `para`. */
export async function doEmail(para, caminho) {
  let link;
  await expect(() => {
    const emails = readFileSync("loja.log", "utf8")
      .split("\n")
      .filter((l) => l.startsWith("{"))
      .map((l) => JSON.parse(l))
      .filter((l) => l.nivel === "email" && l.para === para);
    link = emails.map((e) => e.texto.match(/https?:\S+/)[0]).findLast((l) => new URL(l).pathname === caminho);
    expect(link, `o e-mail de ${caminho} para ${para}`).toBeTruthy();
  }).toPass({ timeout: 10_000 });
  return link;
}
