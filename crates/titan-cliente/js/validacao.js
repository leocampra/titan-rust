// Regras de validação (T118) em JavaScript: o espelho do
// `titan_runtime::validacao`. O `validar()` gerado para o navegador chama
// estas funções, e as mensagens são as mesmas do servidor, palavra por
// palavra — é o que permite validar no cliente com o mesmo código (Fatia 5).
//
// `erros` é o Map caminho do campo → mensagem; só a primeira falha de cada
// caminho fica.

import { caracteres, float_para_texto, string_len } from "./nucleo.js";

function registra(erros, campo, mensagem) {
  if (!erros.has(campo)) erros.set(campo, mensagem);
}

function quantidade(min, max, singular, plural) {
  if (min === max) {
    return `deve ter exatamente ${min} ${min === 1 ? singular : plural}`;
  }
  return `deve ter entre ${min} e ${max} ${plural}`;
}

/** `tamanho a..b` numa string: conta caracteres, não bytes. */
export function tamanho_texto(erros, campo, valor, min, max) {
  const n = caracteres(valor);
  if (n < min || n > max) {
    registra(erros, campo, quantidade(min, max, "caractere", "caracteres"));
  }
}

/** `tamanho a..b` num array ou map (`n` é o número de itens ou entradas). */
export function tamanho_itens(erros, campo, n, min, max, singular, plural) {
  if (n < min || n > max) registra(erros, campo, quantidade(min, max, singular, plural));
}

export function minimo_inteiro(erros, campo, valor, min) {
  if (valor < min) registra(erros, campo, `deve ser no mínimo ${min}`);
}

export function maximo_inteiro(erros, campo, valor, max) {
  if (valor > max) registra(erros, campo, `deve ser no máximo ${max}`);
}

/** `NaN` nunca passa. O limite sai formatado como o float do Rust. */
export function minimo_float(erros, campo, valor, min) {
  if (Number.isNaN(valor) || valor < min) {
    registra(erros, campo, `deve ser no mínimo ${float_para_texto(min)}`);
  }
}

/** `minimo` num `decimal` (T146): pelo valor, com o limite como foi escrito. */
export function minimo_decimal(erros, campo, valor, min) {
  if (valor.titan_compara(min) < 0) registra(erros, campo, `deve ser no mínimo ${min}`);
}

export function maximo_decimal(erros, campo, valor, max) {
  if (valor.titan_compara(max) > 0) registra(erros, campo, `deve ser no máximo ${max}`);
}

export function maximo_float(erros, campo, valor, max) {
  if (Number.isNaN(valor) || valor > max) {
    registra(erros, campo, `deve ser no máximo ${float_para_texto(max)}`);
  }
}

// `char::is_whitespace` e `char::is_control` do Rust são as propriedades
// Unicode White_Space e Cc. O `\s` do JavaScript não serve: inclui U+FEFF.
const ESPACO_OU_CONTROLE = /[\p{White_Space}\p{Cc}]/u;

/** A forma de um e-mail (a mesma conferência do Rust). */
export function e_email(v) {
  if (string_len(v) > 254 || ESPACO_OU_CONTROLE.test(v)) return false;
  const arroba = v.indexOf("@");
  if (arroba < 0) return false;
  const local = v.slice(0, arroba);
  const dominio = v.slice(arroba + 1);
  return (
    local.length > 0 &&
    !dominio.includes("@") &&
    dominio.includes(".") &&
    dominio
      .split(".")
      .every((rotulo) => rotulo.length > 0 && !rotulo.startsWith("-") && !rotulo.endsWith("-"))
  );
}

export function email(erros, campo, valor) {
  if (!e_email(valor)) registra(erros, campo, "deve ser um e-mail válido");
}

/** `http://` ou `https://` seguido de um host sem espaço. */
export function e_url(v) {
  let resto;
  if (v.startsWith("https://")) resto = v.slice(8);
  else if (v.startsWith("http://")) resto = v.slice(7);
  else return false;
  const host = resto.split(/[/?#]/)[0];
  return (
    host.length > 0 &&
    !ESPACO_OU_CONTROLE.test(v) &&
    !host.startsWith(".") &&
    !host.endsWith(".")
  );
}

export function url(erros, campo, valor) {
  if (!e_url(valor)) {
    registra(erros, campo, "deve ser uma URL válida (http:// ou https://)");
  }
}

export function um_de_texto(erros, campo, valor, opcoes) {
  if (!opcoes.includes(valor)) {
    registra(erros, campo, `deve ser um destes: ${opcoes.join(", ")}`);
  }
}

export function um_de_inteiro(erros, campo, valor, opcoes) {
  if (!opcoes.includes(valor)) {
    registra(erros, campo, `deve ser um destes: ${opcoes.join(", ")}`);
  }
}

const expressoes = new Map();

/**
 * `formato "regex"`: a expressão casa com o valor **inteiro**. Compilada uma
 * vez por padrão, com a flag `u` (code points, como o crate `regex`). As
 * diferenças de sintaxe entre o `regex` do Rust e o RegExp ficam no ADR 0036.
 */
export function formato(erros, campo, valor, padrao) {
  let re = expressoes.get(padrao);
  if (re === undefined) {
    try {
      re = new RegExp(`^(?:${padrao})$`, "u");
    } catch {
      re = null;
    }
    expressoes.set(padrao, re);
  }
  if (re === null || !re.test(valor)) {
    registra(erros, campo, "não está no formato esperado");
  }
}

/** Os erros de um record aninhado, com o caminho do campo na frente. */
export function aninhado(erros, prefixo, sub) {
  for (const [campo, mensagem] of sub) {
    const caminho = `${prefixo}.${campo}`;
    if (!erros.has(caminho)) erros.set(caminho, mensagem);
  }
}

/** `tamanho_maximo "5 MB"` (T175): cada arquivo do campo até `maximo` bytes. */
export function tamanho_maximo(erros, campo, arquivos, maximo, escrito) {
  if (arquivos.some((a) => a.tamanho > maximo)) registra(erros, campo, `deve ter até ${escrito}`);
}

/** `tipos "image/png", ...` (T175): pelos bytes; `lista` é a da mensagem. */
export function tipos(erros, campo, arquivos, aceitos, lista) {
  if (!arquivos.every((a) => aceitos.includes(a.tipo))) registra(erros, campo, `deve ser ${lista}`);
}
