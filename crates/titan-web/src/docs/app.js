// A página /docs do Titan Web (T131): lê /openapi.json e monta a lista de
// rotas, com um formulário para experimentar cada uma. Sem dependência e
// sem nada inline, para caber na CSP `default-src 'self'`.

const raiz = document.getElementById("rotas");

function el(tag, attrs = {}, ...filhos) {
  const no = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === "classe") no.className = v;
    else no.setAttribute(k, v);
  }
  for (const f of filhos) {
    if (f !== null && f !== undefined) no.append(f);
  }
  return no;
}

function resolve(doc, schema, vistos = new Set()) {
  if (!schema || typeof schema !== "object") return schema;
  if (schema.$ref) {
    const nome = schema.$ref.split("/").pop();
    if (vistos.has(nome)) return { $ref: nome };
    const proximo = new Set(vistos).add(nome);
    return resolve(doc, doc.components.schemas[nome], proximo);
  }
  if (Array.isArray(schema)) return schema.map((s) => resolve(doc, s, vistos));
  const saida = {};
  for (const [k, v] of Object.entries(schema)) saida[k] = resolve(doc, v, vistos);
  return saida;
}

function exemplo(schema) {
  if (!schema) return null;
  if (schema.default !== undefined) return schema.default;
  if (schema.enum) return schema.enum[0];
  if (schema.anyOf) return exemplo(schema.anyOf[0]);
  if (schema.oneOf) return exemplo(schema.oneOf[0]);
  if (schema.const !== undefined) return schema.const;
  const tipo = Array.isArray(schema.type) ? schema.type[0] : schema.type;
  switch (tipo) {
    case "object": {
      const o = {};
      for (const [k, v] of Object.entries(schema.properties || {})) o[k] = exemplo(v);
      return o;
    }
    case "array":
      return schema.prefixItems ? schema.prefixItems.map(exemplo) : [];
    case "integer":
    case "number":
      return schema.minimum ?? 0;
    case "boolean":
      return false;
    case "string":
      return schema.format === "email" ? "nome@exemplo.com" : "texto";
    default:
      return null;
  }
}

function tabelaDeParametros(parametros) {
  const corpo = el("tbody");
  for (const p of parametros) {
    corpo.append(
      el(
        "tr",
        {},
        el("td", {}, el("code", {}, p.name)),
        el("td", {}, p.in === "path" ? "caminho" : "query"),
        el("td", {}, JSON.stringify(p.schema)),
        el("td", {}, p.required ? "sim" : "não"),
      ),
    );
  }
  return el(
    "table",
    {},
    el("thead", {}, el("tr", {}, el("th", {}, "nome"), el("th", {}, "onde"), el("th", {}, "tipo"), el("th", {}, "obrigatório"))),
    corpo,
  );
}

function experimentar(caminho, metodo, op, corpoExemplo) {
  const caixa = el("div", { classe: "experimentar" });
  const campos = {};
  for (const p of op.parameters || []) {
    const entrada = el("input", { placeholder: p.required ? "obrigatório" : "opcional" });
    campos[p.name] = { p, entrada };
    caixa.append(el("label", {}, `${p.name} (${p.in === "path" ? "caminho" : "query"})`), entrada);
  }
  let texto = null;
  if (op.requestBody) {
    texto = el("textarea");
    texto.value = JSON.stringify(corpoExemplo, null, 2);
    caixa.append(el("label", {}, "corpo (JSON)"), texto);
  }
  const saida = el("pre");
  const botao = el("button", { type: "button" }, "Enviar");
  botao.addEventListener("click", async () => {
    let url = caminho;
    const query = new URLSearchParams();
    for (const { p, entrada } of Object.values(campos)) {
      if (entrada.value === "") continue;
      if (p.in === "path") url = url.replace(`{${p.name}}`, encodeURIComponent(entrada.value));
      else query.append(p.name, entrada.value);
    }
    if ([...query].length) url += `?${query}`;
    const opcoes = { method: metodo.toUpperCase(), headers: {} };
    if (texto) {
      opcoes.body = texto.value;
      opcoes.headers["content-type"] = "application/json";
    }
    saida.textContent = "…";
    try {
      const r = await fetch(url, opcoes);
      const corpo = await r.text();
      saida.textContent = `${r.status} ${r.statusText}\n\n${corpo}`;
    } catch (e) {
      saida.textContent = `falhou: ${e}`;
    }
  });
  caixa.append(botao, saida);
  return caixa;
}

function rota(doc, caminho, metodo, op) {
  const corpo = el("div", { classe: "corpo" });
  if (op.parameters && op.parameters.length) {
    corpo.append(el("h3", {}, "Parâmetros"), tabelaDeParametros(op.parameters));
  }
  let corpoExemplo = null;
  if (op.requestBody) {
    const schema = resolve(doc, op.requestBody.content["application/json"].schema);
    corpoExemplo = exemplo(schema);
    corpo.append(el("h3", {}, "Corpo"), el("pre", {}, JSON.stringify(schema, null, 2)));
  }
  const respostas = el("tbody");
  for (const [status, r] of Object.entries(op.responses)) {
    const resposta = r.$ref ? doc.components.responses[r.$ref.split("/").pop()] : r;
    respostas.append(el("tr", {}, el("td", {}, status), el("td", {}, resposta.description)));
  }
  corpo.append(el("h3", {}, "Respostas"), el("table", {}, respostas));
  corpo.append(el("h3", {}, "Experimentar"), experimentar(caminho, metodo, op, corpoExemplo));
  return el(
    "details",
    { classe: "rota" },
    el(
      "summary",
      {},
      el("span", { classe: `metodo ${metodo}` }, metodo.toUpperCase()),
      el("span", { classe: "caminho" }, caminho),
      el("span", { classe: "controlador" }, op.summary || ""),
    ),
    corpo,
  );
}

async function iniciar() {
  try {
    const doc = await (await fetch("/openapi.json")).json();
    document.getElementById("titulo").textContent = doc.info.title;
    document.title = `${doc.info.title} · API`;
    raiz.replaceChildren();
    for (const [caminho, metodos] of Object.entries(doc.paths)) {
      for (const [metodo, op] of Object.entries(metodos)) {
        raiz.append(rota(doc, caminho, metodo, op));
      }
    }
  } catch (e) {
    raiz.replaceChildren(el("p", { classe: "erro" }, `Não foi possível ler /openapi.json: ${e}`));
  }
}

iniciar();
