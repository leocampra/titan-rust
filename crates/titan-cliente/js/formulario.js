// O formulário no navegador (T164): o aprimoramento progressivo do
// `<form acao>` de uma página do servidor.
//
// O servidor marca o formulário de alteração com `data-titan-form="modulo:
// Record"` (o record do corpo da rota). Este módulo intercepta o envio:
//
// 1. decodifica os campos no record, com as regras e as mensagens do
//    servidor (`DoFormulario` e `DaQuery` do `titan-web`): o `string` aceita
//    `""`; nos outros tipos, `""` é "não veio"; a caixa desmarcada é
//    `false`; a lista é a chave repetida; o `padrao` vale quando o campo não
//    veio; o enum vem pelo nome da variante;
// 2. roda o `titan_validar` do record (T118), o mesmo do servidor;
// 3. com erro, mostra as mensagens nos `{@erro}` sem ir ao servidor;
//    (o arquivo escolhido é lido só no começo, para o tipo: `arquivo.js`);
// 4. sem erro, envia por `fetch` com `X-Titan-Form: 1` (com arquivo, em
//    `multipart/form-data`). O 422 aparece no formulário; o `204` com `X-Titan-Destino` (o 303 do controlador) leva
//    o navegador até lá; outra resposta em HTML vira a página.
//
// Sem JavaScript, ou se a rede falhar, o envio comum (com o PRG da T162)
// faz o mesmo. O decodificador não depende do DOM e é testado no Node, com
// paridade por oráculo contra o servidor.

import { Arquivo } from "./arquivo.js";
import { debug_texto } from "./nucleo.js";
import { esconde_senhas, prepara_senhas } from "./senha.js";

function genero(tipo) {
  return typeof tipo === "string" ? tipo : tipo[0];
}

const INTEIRO = /^[+-]?[0-9]+$/;
const LIMITE_I64 = 2n ** 63n;
// O `f64::from_str` do Rust: sinal, dígitos com ponto opcional e expoente,
// ou `inf`/`infinity`/`nan` (que o servidor recusa por não serem finitos).
const FLOAT = /^[+-]?(([0-9]+\.?[0-9]*|\.[0-9]+)([eE][+-]?[0-9]+)?|inf|infinity|nan)$/i;


/**
 * O número como uma pessoa o digita: `149,90` e `1.149,90` viram `149.90` e
 * `1149.90`. Sem vírgula, o texto fica como está (o `com_ponto` do servidor).
 * Num idioma que separa as casas com o ponto, o servidor marca o formulário com
 * `data-titan-ponto`, e a vírgula não vale (`virgula` é `false`).
 */
const COM_VIRGULA = /^(-?)([0-9]+|[0-9]{1,3}(?:\.[0-9]{3})+),([0-9]+)$/;
function com_ponto(texto, virgula) {
  const m = virgula ? COM_VIRGULA.exec(texto) : null;
  return m === null ? texto : `${m[1]}${m[2].replaceAll(".", "")}.${m[3]}`;
}

/** O campo recebe arquivo (T175): `web.Arquivo`, `T?` ou lista dele. */
function de_arquivo(tipo) {
  const g = genero(tipo);
  return g === "arquivo" || ((g === "opcional" || g === "array") && genero(tipo[1]) === "arquivo");
}

/** Um valor de escalar a partir do último texto da chave, ou o erro. */
function escalar(tipo, texto, virgula) {
  const errado = (nome) => ({ erro: `esperava ${nome}, veio ${debug_texto(texto)}` });
  switch (genero(tipo)) {
    case "string":
      return { valor: texto };
    case "arquivo":
      // Aqui o "texto" já é o `Arquivo` lido do `<input type="file">`.
      return { valor: texto };
    case "integer": {
      if (!INTEIRO.test(texto)) return errado("integer");
      const n = BigInt(texto);
      if (n < -LIMITE_I64 || n >= LIMITE_I64) return errado("integer");
      // O servidor aceita, mas o integer do JS só vai até ±(2^53 − 1)
      // (ADR 0036): quem decide é ele.
      if (n > BigInt(Number.MAX_SAFE_INTEGER) || n < BigInt(Number.MIN_SAFE_INTEGER)) return { indeciso: true };
      return { valor: Number(n) };
    }
    case "float": {
      const lido = com_ponto(texto, virgula);
      if (!FLOAT.test(lido)) return errado("float");
      const x = Number(lido.replace(/^([+-]?)inf(inity)?$/i, "$1Infinity"));
      return Number.isFinite(x) ? { valor: x } : errado("float");
    }
    case "boolean":
      if (texto === "on" || texto === "true" || texto === "1") return { valor: true };
      if (texto === "false" || texto === "0") return { valor: false };
      return errado("boolean");
    case "decimal": {
      const lido = tipo[1](com_ponto(texto, virgula));
      return lido.erro === undefined ? { valor: lido.valor } : errado("decimal");
    }
    case "data":
    case "data_hora": {
      const lido = tipo[1](texto);
      return lido.erro === undefined ? { valor: lido.valor } : errado(genero(tipo));
    }
    case "enum": {
      const E = tipo[1]();
      const variantes = E.$json.variantes;
      if (variantes.some(([, campos]) => campos.length > 0)) return { indeciso: true };
      if (variantes.some(([nome]) => nome === texto)) return { valor: new E(texto, []) };
      const nomes = variantes.map(([nome]) => nome);
      const quais = nomes.length > 1 ? `${nomes.slice(0, -1).join(", ")} ou ${nomes.at(-1)}` : nomes.join("");
      return { erro: `esperava ${E.$json.nome} (${quais}), veio ${debug_texto(texto)}` };
    }
    default:
      // Record, map: o servidor responde 415 a esse formulário.
      return { indeciso: true };
  }
}

/** Os valores da chave (pelo menos um) no tipo do campo. */
function de_valores(tipo, valores, virgula) {
  switch (genero(tipo)) {
    case "opcional":
      return de_valores(tipo[1], valores, virgula);
    case "array": {
      const itens = [];
      for (let i = 0; i < valores.length; i++) {
        const r = escalar(tipo[1], valores[i], virgula);
        if (r.erro !== undefined) return { erro: `item ${i + 1}: ${r.erro}` };
        if (r.indeciso) return r;
        itens.push(r.valor);
      }
      return { valor: itens };
    }
    default:
      return escalar(tipo, valores.at(-1), virgula);
  }
}

/** O valor quando a chave não veio; `undefined` é obrigatório. */
function ausente(tipo) {
  switch (genero(tipo)) {
    case "boolean":
      return false;
    case "opcional":
      return null;
    case "array":
      return [];
    default:
      return undefined;
  }
}

/**
 * Decodifica as entradas de um formulário (`[[nome, valor], ...]`, na
 * ordem) no record `Classe`, como o servidor. Devolve `{ valor, erros,
 * indeciso, lidos }`: `erros` é um `Map` de campo → mensagem; `indeciso`
 * diz que algum campo só o servidor sabe ler (e aí `valor` é `null`);
 * `lidos` tem os campos que se leram.
 */
export function decodifica_formulario(Classe, entradas, virgula = true) {
  const valores = {};
  const erros = new Map();
  let indeciso = false;
  for (const [nome, prop, tipo, padrao] of Classe.$json.campos) {
    const g = genero(tipo);
    const vazio_e_valor = g === "string";
    const ausencia_e_valor = g === "boolean" || g === "array";
    const arquivo = de_arquivo(tipo);
    const textos = entradas
      .filter(([k, v]) => k === nome && v instanceof Arquivo === arquivo && (vazio_e_valor || v !== ""))
      .map(([, v]) => v);
    if (textos.length === 0) {
      if (padrao && !ausencia_e_valor) {
        valores[prop] = padrao();
        continue;
      }
      const a = ausente(tipo);
      if (a === undefined) erros.set(nome, "obrigatório");
      else valores[prop] = a;
      continue;
    }
    const r = de_valores(tipo, textos, virgula);
    if (r.erro !== undefined) erros.set(nome, r.erro);
    else if (r.indeciso) indeciso = true;
    else valores[prop] = r.valor;
  }
  const valor = erros.size > 0 || indeciso ? null : new Classe(valores);
  return { valor, erros, indeciso, lidos: valores };
}

/**
 * As entradas de um `FormData` para o decodificador (T175): o texto como
 * está, e cada `File` como [`Arquivo`]. O `<input type="file">` sem nada
 * escolhido manda um arquivo sem nome, e isso é "não veio".
 */
export async function le_entradas(entradas) {
  const lidas = [];
  for (const [nome, valor] of entradas) {
    if (typeof valor === "string") lidas.push([nome, valor]);
    else if (valor.name !== "") lidas.push([nome, await Arquivo.de(valor)]);
  }
  return lidas;
}

/**
 * Os erros de um envio, como o servidor os daria: os da conversão e os do
 * `titan_validar` do record. Se um campo não se leu, as regras dos outros
 * valem do mesmo jeito (T198): a pessoa vê tudo de uma vez. `null` quando só
 * o servidor sabe.
 */
export function erros_do_envio(Classe, entradas, virgula = true) {
  const { valor, erros, indeciso, lidos } = decodifica_formulario(Classe, entradas, virgula);
  const validar = typeof Classe.titan_validar === "function" ? Classe.titan_validar : () => new Map();
  if (erros.size > 0) return new Map([...erros, ...validar(lidos, lidos)]);
  return indeciso ? null : validar(valor);
}

// ---- no navegador ------------------------------------------------------------

const ID_GERAL = "titan-erro-formulario";

function campos_de(form, nome) {
  return [...form.elements].filter((el) => el.name === nome);
}

/**
 * O `<span>` do `{@erro}` do campo: o que o servidor desenhou (vazio, no
 * lugar que o autor escolheu), ou um novo depois do último campo com o
 * nome, com a classe de escopo do CSS (`t-...`) que o campo tiver.
 */
function span_do_erro(form, nome) {
  const id = `titan-erro-${nome}`;
  let span = form.querySelector(`#${CSS.escape(id)}`);
  if (!span) {
    const campo = campos_de(form, nome).at(-1);
    if (!campo) return null;
    span = document.createElement("span");
    span.className = "titan-erro";
    for (const c of campo.classList) {
      if (c.startsWith("t-")) span.classList.add(c);
    }
    span.id = id;
    span.setAttribute("role", "alert");
    campo.after(span);
  }
  return span;
}

function limpa(form) {
  for (const el of form.querySelectorAll("[aria-invalid]")) {
    el.removeAttribute("aria-invalid");
    if (el.getAttribute("aria-describedby")?.startsWith("titan-erro-")) el.removeAttribute("aria-describedby");
  }
  for (const span of form.querySelectorAll(".titan-erro")) {
    span.textContent = "";
  }
}

/** Mostra os erros (um `Map` ou um objeto campo → mensagem) no formulário. */
function mostra(form, erros) {
  limpa(form);
  const pares = erros instanceof Map ? [...erros] : Object.entries(erros);
  const gerais = [];
  let primeiro = null;
  for (const [nome, mensagem] of pares) {
    const campos = campos_de(form, nome);
    // Sem campo com o nome, só no `{@erro}` escrito (o `{@erro id}` da T190).
    const span = span_do_erro(form, nome);
    if (!span) {
      gerais.push(`${nome}: ${mensagem}`);
      continue;
    }
    span.textContent = mensagem;
    for (const campo of campos) {
      campo.setAttribute("aria-invalid", "true");
      campo.setAttribute("aria-describedby", span.id);
    }
    // O foco vai ao primeiro da página, e não ao primeiro da lista.
    if (campos[0] && (!primeiro || primeiro.compareDocumentPosition(campos[0]) & 2)) primeiro = campos[0];
  }
  if (gerais.length > 0) mensagem_geral(form, gerais.join(" "));
  primeiro?.focus();
}

function mensagem_geral(form, texto) {
  let p = form.querySelector(`#${ID_GERAL}`);
  if (!p) {
    p = document.createElement("p");
    p.className = "titan-erro";
    p.id = ID_GERAL;
    p.setAttribute("role", "alert");
    form.prepend(p);
  }
  p.textContent = texto;
}

/** O envio comum, sem passar por aqui de novo. */
function envio_comum(form, submitter) {
  form.dataset.titanComum = "1";
  form.requestSubmit(submitter ?? undefined);
}

async function intercepta(evento) {
  const form = evento.target;
  if (!(form instanceof HTMLFormElement) || evento.defaultPrevented) return;
  const alvo = form.getAttribute("data-titan-form");
  if (!alvo) return;
  esconde_senhas(form);
  if (form.dataset.titanComum) {
    delete form.dataset.titanComum;
    return;
  }
  evento.preventDefault();
  if (form.getAttribute("aria-busy") === "true") return;
  const submitter = evento.submitter;
  const dados = new FormData(form, submitter ?? undefined);
  const envio = form.enctype === "multipart/form-data";
  const [modulo, nome] = alvo.split(":");
  let Classe;
  try {
    Classe = (await import(`/_titan/${modulo}.js`))[nome];
  } catch {
    Classe = undefined;
  }
  if (Classe?.$json) {
    let entradas;
    try {
      entradas = await le_entradas(dados);
    } catch {
      // O arquivo escolhido mudou ou sumiu do disco: quem diz é o envio.
      entradas = null;
    }
    const erros = entradas && erros_do_envio(Classe, entradas, form.dataset.titanPonto === undefined);
    if (erros && erros.size > 0) {
      mostra(form, erros);
      return;
    }
  }
  form.setAttribute("aria-busy", "true");
  let resposta;
  try {
    resposta = await fetch(form.action, {
      method: "POST",
      // Com `FormData`, o navegador escreve o `multipart/form-data` e a
      // fronteira dele.
      body: envio ? dados : new URLSearchParams([...dados].filter(([, v]) => typeof v === "string")),
      headers: { "x-titan-form": "1", accept: "text/html, application/json" },
      credentials: "same-origin",
    });
  } catch {
    form.removeAttribute("aria-busy");
    envio_comum(form, submitter);
    return;
  }
  form.removeAttribute("aria-busy");
  const destino = resposta.headers.get("x-titan-destino");
  if (destino !== null) {
    location.assign(destino);
    return;
  }
  const tipo = resposta.headers.get("content-type") ?? "";
  if (resposta.status === 422 && tipo.includes("json")) {
    const corpo = await resposta.json();
    mostra(form, corpo.erros ?? {});
    return;
  }
  if (tipo.includes("html")) {
    const html = await resposta.text();
    document.open();
    document.write(html);
    document.close();
    // O `open` tira os eventos do documento, e este módulo não roda de novo.
    comeca();
    return;
  }
  if (!resposta.ok) {
    let texto = `O envio falhou (${resposta.status}).`;
    try {
      const corpo = await resposta.json();
      if (corpo.erro) texto = corpo.erro;
      // O 500 leva o id da requisição, o que se informa ao pedir ajuda.
      if (corpo.id) texto = `${texto} (código ${corpo.id})`;
    } catch {
      // O corpo não é JSON: fica a mensagem com o status.
    }
    mensagem_geral(form, texto);
    return;
  }
  location.reload();
}

// A validação nativa (`required`, `min`, `pattern`...) barraria o envio
// antes do `submit` e mostraria os balões do navegador: com este módulo, as
// mensagens são as do servidor, nos `{@erro}`. Sem JavaScript, os
// atributos continuam valendo.
function comeca() {
  document.addEventListener("submit", intercepta);
  for (const form of document.querySelectorAll("form[data-titan-form]")) {
    form.noValidate = true;
  }
  prepara_senhas();
}

if (typeof document !== "undefined" && typeof window !== "undefined") {
  // Um módulo roda depois de o documento ser lido: os formulários já estão
  // lá.
  comeca();
}
