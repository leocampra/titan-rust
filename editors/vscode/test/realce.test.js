// O realce, com o mesmo motor do VS Code (vscode-textmate e oniguruma).
//
// A gramática do HTML é do VS Code e não vem com a extensão: os testes usam
// uma pequena no lugar dela. `TITAN_GRAMATICA_HTML=pasta` usa a de verdade
// (`html.json` e `html-derivative.json`, de microsoft/vscode/extensions/html).

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const oniguruma = require("vscode-oniguruma");
const { Registry, INITIAL, parseRawGrammar } = require("vscode-textmate");

const pasta = path.join(__dirname, "..");
const pacote = JSON.parse(fs.readFileSync(path.join(pasta, "package.json"), "utf8"));
const injetadas = pacote.contributes.grammars.filter((g) => g.injectTo);

const HTML_DE_TESTE = {
  scopeName: "text.html.basic",
  patterns: [
    { name: "comment.block.html", begin: "<!--", end: "-->" },
    {
      name: "meta.embedded.block.html",
      begin: "<(style)>",
      end: "</style>",
      patterns: [{ name: "source.css", match: "[a-z]+" }],
    },
    {
      name: "meta.tag.html",
      begin: "</?([A-Za-z][\\w.]*)",
      beginCaptures: { 1: { name: "entity.name.tag.html" } },
      end: ">",
      patterns: [{ name: "string.quoted.double.html", begin: '"', end: '"' }],
    },
  ],
};

async function gramatica(escopo) {
  const wasm = fs.readFileSync(require.resolve("vscode-oniguruma/release/onig.wasm"));
  await oniguruma.loadWASM(wasm.buffer.slice(wasm.byteOffset, wasm.byteOffset + wasm.byteLength)).catch(() => {});
  const le = (arquivo) => parseRawGrammar(fs.readFileSync(arquivo, "utf8"), arquivo);
  const deFora = process.env.TITAN_GRAMATICA_HTML;
  const registro = new Registry({
    onigLib: Promise.resolve({
      createOnigScanner: (fontes) => new oniguruma.OnigScanner(fontes),
      createOnigString: (texto) => new oniguruma.OnigString(texto),
    }),
    loadGrammar: async (nome) => {
      const nossa = pacote.contributes.grammars.find((g) => g.scopeName === nome);
      if (nossa) return le(path.join(pasta, nossa.path));
      if (nome === "text.html.basic" && deFora) return le(path.join(deFora, "html.json"));
      if (nome === "text.html.derivative" && deFora) return le(path.join(deFora, "html-derivative.json"));
      return nome === "text.html.basic" ? HTML_DE_TESTE : null;
    },
    getInjections: (nome) => injetadas.filter((g) => g.injectTo.includes(nome)).map((g) => g.scopeName),
  });
  return registro.loadGrammar(escopo);
}

/** Os escopos de cada pedaço: `[texto, "escopo escopo ..."]`. */
async function pedacos(escopo, fonte) {
  const g = await gramatica(escopo);
  let pilha = INITIAL;
  const saida = [];
  for (const linha of fonte.split("\n")) {
    const r = g.tokenizeLine(linha, pilha);
    pilha = r.ruleStack;
    for (const t of r.tokens) saida.push([linha.slice(t.startIndex, t.endIndex), t.scopes.join(" ")]);
  }
  return saida;
}

function confere(achados, esperados) {
  let i = 0;
  for (const [texto, escopo] of esperados) {
    const em = achados.findIndex(([t], k) => k >= i && t.trim() === texto);
    assert.notEqual(em, -1, `não achei ${JSON.stringify(texto)} em ${JSON.stringify(achados.slice(i), null, 1)}`);
    assert.ok(achados[em][1].includes(escopo), `${texto}: esperava ${escopo}, veio ${achados[em][1]}`);
    i = em + 1;
  }
}

const HTML = process.env.TITAN_GRAMATICA_HTML ? "text.html.derivative" : "text.html.basic";

test("t191: as declarações do Titan Web", async () => {
  const fonte = `import catalogo
componente Cartao
    prop produto: catalogo.Produto
    estado aberto: boolean = false
    visao "cartao.html"
end
modelo Usuario
    nome: string               tamanho 1..80
    email: string              tamanho 3..254, formato email, unico
    criado_em: data_hora       automatico
    nasceu: data
end
rotas web
    erro -> paginas.erro
    get "/" -> inicio como tela
    grupo "/fotos" com contas.exige_admin
    end
end
tarefas
    a_cada "1h" -> limpa
end`;
  confere(await pedacos("source.titan", fonte), [
    ["import", "keyword.other"],
    ["componente", "keyword.other"],
    ["Cartao", "entity.name.type"],
    ["prop", "keyword.other"],
    ["produto", "variable.other.property"],
    ["estado", "keyword.other"],
    ["visao", "keyword.other"],
    ["modelo", "keyword.other"],
    ["string", "storage.type"],
    ["tamanho", "storage.modifier"],
    ["80", "constant.numeric"],
    ["tamanho", "storage.modifier"],
    ["formato", "storage.modifier"],
    ["unico", "storage.modifier"],
    ["data_hora", "storage.type"],
    ["automatico", "storage.modifier"],
    ["data", "storage.type"],
    ["rotas", "keyword.other"],
    ["web", "storage.modifier"],
    ["paginas", "entity.name.namespace"],
    ["erro", "entity.name.function"],
    ["get", "keyword.other"],
    ["inicio", "entity.name.function"],
    ["tela", "storage.modifier"],
    ["grupo", "keyword.other"],
    ["com", "keyword.other"],
    ["tarefas", "keyword.other"],
    ["a_cada", "keyword.other"],
    ["limpa", "entity.name.function"],
  ]);
});

test("t191: as palavras do Titan Web são nomes comuns fora do lugar delas", async () => {
  const fonte = `local estado = modelo.prop
local tamanho = visao(rotas, 1)
get = grupo
data.agora()`;
  const achados = await pedacos("source.titan", fonte);
  const palavras = ["estado", "modelo", "prop", "tamanho", "visao", "rotas", "get", "grupo", "data"];
  for (const [texto, escopo] of achados) {
    for (const palavra of palavras.filter((p) => texto.split(/\W+/).includes(p))) {
      assert.ok(!/keyword\.other|storage/.test(escopo), `${palavra}: ${escopo}`);
    }
  }
});

test("t192: o template", async () => {
  const fonte = `<ui.Moldura titulo={"Avaliar " .. produto.nome} class="a {classe}">
  {#para p, i em produtos}
    {#se p.preco > 10 and not nil}<b>{rota("detalhe", p.id)}</b>{:senao se x}{f({a = 1})} fim{/se}
  {:vazio}
  {/para}
  {@erro nome}
</ui.Moldura>`;
  const achados = await pedacos(HTML, fonte);
  confere(achados, [
    ["ui.Moldura", "entity.name.tag"],
    ["{", "punctuation.section.embedded.begin"],
    ["Avaliar", "meta.embedded.titan string.quoted.double.titan"],
    ["..", "keyword.operator.titan"],
    ["}", "punctuation.section.embedded.end"],
    ["{", "string.quoted.double.html meta.embedded.titan"],
    ["classe", "meta.embedded.titan"],
    ["}", "punctuation.section.embedded.end"],
    ["#para", "keyword.control.titan"],
    ["em", "keyword.control.titan"],
    ["#se", "keyword.control.titan"],
    ["10", "constant.numeric"],
    ["and", "keyword.operator.logical"],
    ["nil", "constant.language"],
    ["b", "entity.name.tag"],
    ["rota", "entity.name.function.titan"],
    ["detalhe", "string.quoted.double.titan"],
    ["b", "entity.name.tag"],
    [":senao se", "keyword.control.titan"],
    ["f", "entity.name.function.titan"],
    ["1", "constant.numeric"],
    ["/se", "keyword.control.titan"],
    [":vazio", "keyword.control.titan"],
    ["/para", "keyword.control.titan"],
    ["@erro", "keyword.control.titan"],
    ["ui.Moldura", "entity.name.tag"],
  ]);
  const fim = achados.find(([t]) => t.trim() === "fim");
  assert.ok(!fim[1].includes("meta.embedded"), `o \`}\` de dentro não fecha a expressão: ${fim[1]}`);
});

test("t192: o que não é do template fica como estava", async () => {
  const fonte = `<!-- {comentario} -->
<style>
.a { color: red }
</style>
<p>{{ doVue }}</p>`;
  for (const [texto, escopo] of await pedacos(HTML, fonte)) {
    assert.ok(!escopo.includes("meta.embedded.titan"), `${texto}: ${escopo}`);
  }
});

test("t191: os templates e os módulos dos exemplos não deixam nada aberto", async () => {
  const exemplos = path.join(pasta, "../../examples/web");
  const arquivos = fs
    .readdirSync(exemplos, { recursive: true })
    .filter((a) => /(^|\/)(src|testes)\/[^/]+\.(html|titan)$/.test(a) && !a.includes(".titan/"));
  assert.ok(arquivos.length > 25, `${arquivos.length}`);
  for (const arquivo of arquivos) {
    const html = arquivo.endsWith(".html");
    const g = await gramatica(html ? HTML : "source.titan");
    let pilha = INITIAL;
    for (const linha of fs.readFileSync(path.join(exemplos, arquivo), "utf8").split("\n")) {
      pilha = g.tokenizeLine(linha, pilha).ruleStack;
    }
    assert.equal(pilha.depth, 1, arquivo);
  }
});
