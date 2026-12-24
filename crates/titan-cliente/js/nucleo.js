// Runtime do Titan em JavaScript (T120): a semântica da linguagem para o
// segundo alvo do `titanc`. É o espelho do `titan-runtime` (Rust): mesmos
// nomes, mesmas mensagens em português, mesmos resultados. Onde o JavaScript
// não consegue reproduzir o Rust, o programa para com uma mensagem clara em
// vez de dar um resultado diferente (ADR 0036).
//
// Representação dos valores Titan:
//
//   integer  → Number, sempre inteiro e dentro de ±(2^53 − 1). Uma conta que
//              sai dessa faixa para o programa (no Rust, o i64 daria a volta
//              em 2^63; aqui não há como representar o resultado exato);
//   float    → Number;
//   boolean  → boolean;
//   string   → string (UTF-16 por dentro; `#s` e a ordem seguem o UTF-8 do
//              Rust);
//   nil      → null;
//   {T}      → Array;
//   {K: V}   → Map;
//   record   → objeto da classe do record (o codegen gera a classe);
//   value    → Valor (abaixo), que guarda o tipo junto do dado, porque
//              integer e float são o mesmo Number no JavaScript.
//
// Todo erro de execução é um `ErroTitan`: o equivalente ao `abortar` e ao
// `Erro` falível do Rust. O programa Titan não tem como capturá-lo; quem o
// trata é o ponto de entrada (`executar`), que escreve a mensagem em stderr e
// sai com código 1, como o binário Rust.

const processo = globalThis.process;

/** Erro de execução do Titan: a mensagem já está em português. */
export class ErroTitan extends Error {
  constructor(mensagem) {
    super(mensagem);
    this.name = "ErroTitan";
  }
}

/** Para o programa com a mensagem — o `abortar` do runtime Rust. */
export function abortar(mensagem) {
  throw new ErroTitan(mensagem);
}

// ---- saída -----------------------------------------------------------------

// No Node a saída vai para um buffer descarregado em blocos (e no fim, por
// `executar`), porque uma escrita por `print` é lenta demais para programas
// que imprimem muito. No navegador cada linha vai para o console.
let pendente = [];
let pendenteTamanho = 0;

function escritaPadrao(linha) {
  if (processo?.stdout) {
    pendente.push(linha, "\n");
    pendenteTamanho += linha.length + 1;
    if (pendenteTamanho > 1 << 16) descarregar();
  } else {
    console.log(linha);
  }
}

let saida = escritaPadrao;

/**
 * Troca o destino do `print` (testes, ou uma página que mostra a saída) e
 * devolve o anterior. A função recebe a linha sem a quebra.
 */
export function definir_saida(destino) {
  const anterior = saida;
  saida = destino ?? escritaPadrao;
  return anterior;
}

/** Escreve o que estiver no buffer da saída padrão (Node). */
export function descarregar() {
  if (pendente.length > 0) {
    const texto = pendente.join("");
    pendente = [];
    pendenteTamanho = 0;
    processo.stdout.write(texto);
  }
}

/**
 * O render dos templates (Titan Web, T136): o mesmo resultado que o
 * `titan_runtime::html` do Rust.
 */
export function titan_html(s) {
  let saida = "";
  for (const c of s) {
    switch (c) {
      case "&": saida += "&amp;"; break;
      case "<": saida += "&lt;"; break;
      case ">": saida += "&gt;"; break;
      case '"': saida += "&quot;"; break;
      case "'": saida += "&#39;"; break;
      default: saida += c;
    }
  }
  return saida;
}

/** `javascript:`, `vbscript:` e `data:` viram `#` (ver o Rust). */
export function titan_url(s) {
  let limpo = s.replace(/[\t\n\r]/g, "");
  let i = 0;
  while (i < limpo.length && limpo.charCodeAt(i) <= 32) i++;
  limpo = limpo.slice(i);
  const m = /[:/?#]/.exec(limpo);
  if (m && m[0] === ":") {
    const esquema = limpo.slice(0, m.index).replace(/[A-Z]/g, (c) => c.toLowerCase());
    if (esquema === "javascript" || esquema === "vbscript" || esquema === "data") return "#";
  }
  return s;
}

/** As partes do HTML, numa string só. */
/** `{x}` de um `T?` no template (T190): o `nil` não escreve nada. */
export function titan_opcional(v, texto) {
  return v === undefined || v === null ? "" : texto(v);
}

export function titan_junta(partes) {
  return partes.join("");
}

/** `print(s)`: escreve `s` e uma quebra de linha. */
export function print(s) {
  saida(s);
}

/** `a .. b`. */
export function concat(a, b) {
  return a + b;
}

// ---- integer ---------------------------------------------------------------

const MAXIMO = Number.MAX_SAFE_INTEGER; // 2^53 − 1
const MAXIMO_BIG = BigInt(MAXIMO);

function foraDaFaixa() {
  abortar(
    `integer fora da faixa: o resultado passa de ±${MAXIMO}, o maior inteiro ` +
      "exato no JavaScript.",
  );
}

/**
 * Confere o resultado de uma conta de integer: tem de ser um inteiro exato.
 * Também troca o `-0` do JavaScript por `0`, que é o que o i64 do Rust tem.
 */
export function inteiro(x) {
  if (!Number.isSafeInteger(x)) foraDaFaixa();
  return x === 0 ? 0 : x;
}

/** `a / b` com os dois `integer`: o `/` do Rust, que trunca em direção a zero. */
export function div_inteiro(a, b) {
  if (b === 0) abortar("divisão inteira por zero");
  return inteiro(Math.trunc(a / b));
}

/** `a % b` com os dois `integer`: o resto truncado do Rust (sinal de `a`). */
export function resto_inteiro(a, b) {
  if (b === 0) abortar("resto de divisão inteira por zero");
  return inteiro(a % b);
}

/**
 * `a // b` com os dois `integer`: divisão com piso (`-7 // 2` é `-4`).
 * Com operandos exatos, `a / b` em Number nunca arredonda para o inteiro
 * vizinho: a parte fracionária `k/b` fica a mais de meio ulp de 1.
 */
export function idiv(a, b) {
  if (b === 0) abortar("divisão inteira por zero");
  if (b === -1) return inteiro(-a);
  let q = Math.trunc(a / b);
  if (a % b !== 0 && a < 0 !== b < 0) q -= 1;
  return inteiro(q);
}

function deBig(x) {
  if (x > MAXIMO_BIG || x < -MAXIMO_BIG) foraDaFaixa();
  return inteiro(Number(x));
}

// Os operadores de bits do JavaScript são de 32 bits; os do Titan, de 64.
// Por isso passam por BigInt, com o resultado conferido na volta.

/** `a << b`: deslocamento lógico de 64 bits; negativo inverte; ≥ 64 zera. */
export function shl(a, b) {
  if (b <= -64 || b >= 64) return 0;
  const u = BigInt.asUintN(64, BigInt(a));
  const r = b >= 0 ? BigInt.asUintN(64, u << BigInt(b)) : u >> BigInt(-b);
  return deBig(BigInt.asIntN(64, r));
}

/** `a >> b`: o `shl` com a direção invertida. */
export function shr(a, b) {
  if (b <= -64 || b >= 64) return 0;
  return shl(a, -b);
}

/** `a & b`. */
export function band(a, b) {
  return deBig(BigInt.asIntN(64, BigInt(a) & BigInt(b)));
}

/** `a | b`. */
export function bor(a, b) {
  return deBig(BigInt.asIntN(64, BigInt(a) | BigInt(b)));
}

/** `a ~ b` (XOR). */
export function bxor(a, b) {
  return deBig(BigInt.asIntN(64, BigInt(a) ^ BigInt(b)));
}

/** `~a` (NOT bit a bit). */
export function bnot(a) {
  return deBig(BigInt.asIntN(64, ~BigInt(a)));
}

/** `a // b` com float: `Math.floor(a / b)`, como o `.floor()` do Rust. */
export function piso(x) {
  return Math.floor(x);
}

/**
 * `x as integer` com `x: float`: trunca em direção a zero, e `NaN` vira 0,
 * como o `as i64` do Rust. Fora da faixa, o Rust satura em ±2^63; aqui o
 * programa para.
 */
export function float_para_inteiro(x) {
  if (Number.isNaN(x)) return 0;
  const t = Math.trunc(x);
  if (!Number.isSafeInteger(t)) {
    abortar(
      `float fora da faixa do integer: ${float_para_texto(x)} passa de ±${MAXIMO}, ` +
        "o maior inteiro exato no JavaScript.",
    );
  }
  return t === 0 ? 0 : t;
}

// ---- texto -----------------------------------------------------------------

/**
 * Um float como o `Display` do Rust o escreve: os dígitos mais curtos que
 * voltam ao mesmo valor, **sem** notação científica (`1e21` sai com os 22
 * dígitos), `5` e não `5.0`, `-0`, `inf`, `-inf` e `NaN`.
 *
 * O `toExponential()` sem argumento já dá os dígitos mais curtos
 * (ECMA-262, Number::toString). A única diferença para o Rust é o empate:
 * quando dois candidatos igualmente curtos ficam à mesma distância do valor
 * (`1e15 + 0.3` é exatamente `1000000000000000.25`), o JavaScript fica com o
 * dígito par (`.2`) e o `flt2dec` do Rust arredonda para cima (`.3`).
 */
export function float_para_texto(x) {
  if (Number.isNaN(x)) return "NaN";
  if (x === Infinity) return "inf";
  if (x === -Infinity) return "-inf";
  if (x === 0) return Object.is(x, -0) ? "-0" : "0";
  const sinal = x < 0 ? "-" : "";
  const a = Math.abs(x);
  const [mantissa, expoente] = a.toExponential().split("e");
  let digitos = mantissa.replace(".", "");
  const k = Number(expoente) - (digitos.length - 1); // a ≈ digitos × 10^k
  const acima = (BigInt(digitos) + 1n).toString();
  if (Number(`${acima}e${k}`) === a && noMeio(a, BigInt(digitos), k)) digitos = acima;
  return sinal + decimal(digitos, k);
}

/** `a` é exatamente `(d + ½) × 10^k`? Conta exata, em BigInt. */
function noMeio(a, d, k) {
  const dv = new DataView(new ArrayBuffer(8));
  dv.setFloat64(0, a);
  const bits = dv.getBigUint64(0);
  const campo = Number((bits >> 52n) & 0x7ffn);
  let m = bits & 0xfffffffffffffn;
  let e;
  if (campo === 0) e = -1074;
  else {
    m |= 1n << 52n;
    e = campo - 1075;
  }
  // a = m × 2^e; a pergunta é se m × 2^(e+1) == (2d + 1) × 10^k.
  const p = e + 1;
  const esquerda = m * 2n ** BigInt(Math.max(p, 0)) * 10n ** BigInt(Math.max(-k, 0));
  const direita = (2n * d + 1n) * 10n ** BigInt(Math.max(k, 0)) * 2n ** BigInt(Math.max(-p, 0));
  return esquerda === direita;
}

/** `digitos × 10^k` por extenso, sem expoente e sem zeros sobrando. */
function decimal(digitos, k) {
  let fim = digitos.length;
  while (fim > 1 && digitos[fim - 1] === "0") fim--;
  k += digitos.length - fim;
  digitos = digitos.slice(0, fim);
  if (k >= 0) return digitos + "0".repeat(k);
  const ponto = digitos.length + k;
  if (ponto > 0) return digitos.slice(0, ponto) + "." + digitos.slice(ponto);
  return "0." + "0".repeat(-ponto) + digitos;
}

/** Um integer como texto (o `to_string` do i64). */
export function inteiro_para_texto(n) {
  return String(n);
}

// O `len()` do Rust é O(1); aqui é uma contagem. Um laço que pergunta o
// tamanho do mesmo texto a cada passo (o lexer do selfhost faz isso com o
// fonte inteiro) ficaria quadrático: um cache de uma entrada para os textos
// longos resolve. Achado no perfil da T124 (85% do tempo do `titanself`).
let ultimoTexto = "";
let ultimoTamanho = 0;

/** `#s`: o tamanho em **bytes** UTF-8, como no Rust. */
export function string_len(s) {
  if (s.length < 64) return bytes_utf8(s);
  if (s !== ultimoTexto) {
    ultimoTexto = s;
    ultimoTamanho = bytes_utf8(s);
  }
  return ultimoTamanho;
}

function bytes_utf8(s) {
  let n = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c < 0x80) n += 1;
    else if (c < 0x800) n += 2;
    else if (c >= 0xd800 && c <= 0xdbff) {
      n += 4; // par substituto: um caractere fora do plano básico
      i++;
    } else n += 3;
  }
  return n;
}

/** Quantos caracteres (code points) há em `s`. */
export function caracteres(s) {
  let n = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c >= 0xd800 && c <= 0xdbff) i++;
    n++;
  }
  return n;
}

/**
 * Compara dois textos na ordem do Rust (bytes UTF-8, que é a ordem dos code
 * points): -1, 0 ou 1. O `<` do JavaScript compara unidades UTF-16 e põe
 * um caractere fora do plano básico (emoji) antes de U+E000–U+FFFF.
 */
export function compara_texto(a, b) {
  const n = Math.min(a.length, b.length);
  for (let i = 0; i < n; i++) {
    let x = a.charCodeAt(i);
    let y = b.charCodeAt(i);
    if (x !== y) {
      if (x >= 0xd800 && x <= 0xdfff) x += 0x10000;
      if (y >= 0xd800 && y <= 0xdfff) y += 0x10000;
      return x < y ? -1 : 1;
    }
  }
  return a.length === b.length ? 0 : a.length < b.length ? -1 : 1;
}

// ---- array -----------------------------------------------------------------

function indiceZero() {
  abortar("índice 0 inválido: arrays em Titan começam em 1");
}

/**
 * `g.categoria` num modelo (T148): a relação que a consulta não trouxe é
 * `undefined`, e lê-la aborta com o que fazer, como o `Relacao::le` do Rust.
 */
export function carregada(v, modelo, campo) {
  if (v === undefined) {
    abortar(`a relação '${campo}' de '${modelo}' não foi carregada: busque com \`com(${campo})\`.`);
  }
  return v;
}

const UTF8 = new TextEncoder();

/**
 * Um argumento de `rota(nome, args)` (T158) como segmento de caminho: fora
 * as letras e os dígitos ASCII e `-`, `.`, `_` e `~`, cada byte do UTF-8 vira
 * `%XX`, e `.` e `..` sozinhos também, como o `html::segmento` do Rust.
 */
export function segmento(v) {
  let saida = "";
  for (const b of UTF8.encode(String(v))) {
    const c = String.fromCharCode(b);
    saida += /[A-Za-z0-9\-._~]/.test(c) ? c : "%" + b.toString(16).toUpperCase().padStart(2, "0");
  }
  if (saida === ".") return "%2E";
  if (saida === "..") return "%2E%2E";
  return saida;
}

/** `v[i]` (1-based), checado. */
export function array_get(v, i) {
  if (i === 0) indiceZero();
  if (i < 0 || i > v.length) {
    abortar(`índice ${i} fora da faixa (array tem ${v.length} elementos)`);
  }
  return v[i - 1];
}

/** `v[i] = x`: escreve em `1..#v`, acrescenta em `#v + 1`, recusa o resto. */
export function array_set(v, i, x) {
  if (i === 0) indiceZero();
  if (i < 0 || i > v.length + 1) {
    abortar(
      `índice ${i} fora da faixa (array tem ${v.length} elementos; só é possível ` +
        `escrever em 1..${v.length} ou fazer append em ${v.length + 1})`,
    );
  }
  v[i - 1] = x;
}

/** `#v`. */
export function array_len(v) {
  return v.length;
}

// ---- map -------------------------------------------------------------------

/** `m[k]`, checado. */
export function map_get(m, k) {
  if (!m.has(k)) abortar("chave não encontrada no map");
  return m.get(k);
}

/**
 * Um literal de map (`{["a"] = 1}`). O código gerado nunca cita um global do
 * JavaScript (`Map`, `Math`...): um record do usuário chamado `Map` não pode
 * quebrar o programa.
 */
export function mapa(pares) {
  return new Map(pares);
}

/** `m[k] = x`: insere ou substitui. */
export function map_set(m, k, x) {
  m.set(k, x);
}

/** `#m`: o número de entradas (T118). */
export function map_len(m) {
  return m.size;
}

// ---- semântica de valor (ADR 0006) -----------------------------------------

/**
 * Cópia profunda de um composto: a atribuição de array, map, record e
 * `value` copia, como o `clone()` do Rust. Escalares voltam como estão. O
 * objeto copiado mantém a classe (o record continua sendo um `Produto`).
 */
export function clonar(x) {
  if (x === null || typeof x !== "object" || Object.isFrozen(x)) return x;
  if (Array.isArray(x)) return x.map(clonar);
  if (x instanceof Map) {
    const m = new Map();
    for (const [k, v] of x) m.set(k, clonar(v));
    return m;
  }
  const copia = Object.create(Object.getPrototypeOf(x));
  for (const campo of Object.keys(x)) copia[campo] = clonar(x[campo]);
  return copia;
}

/**
 * Igualdade estrutural (`==` entre compostos, e a do `value`): array em
 * ordem, map como conjunto de pares, record só com record da mesma classe.
 * `NaN` não é igual a nada, como no Rust.
 */
export function igual(a, b) {
  if (a === b) return true;
  if (a === null || b === null || typeof a !== "object" || typeof b !== "object") {
    return false;
  }
  if (Array.isArray(a)) {
    if (!Array.isArray(b) || a.length !== b.length) return false;
    for (let i = 0; i < a.length; i++) if (!igual(a[i], b[i])) return false;
    return true;
  }
  if (a instanceof Map) {
    if (!(b instanceof Map) || a.size !== b.size) return false;
    for (const [k, v] of a) if (!b.has(k) || !igual(v, b.get(k))) return false;
    return true;
  }
  if (a instanceof Valor) return b instanceof Valor && igualValor(a, b);
  // Um valor imutável com igualdade própria (o `decimal`, T146): 32.9 é
  // igual a 32.90, como no `PartialEq` do Rust.
  if (typeof a.titan_igual === "function") return a.titan_igual(b);
  if (Object.getPrototypeOf(a) !== Object.getPrototypeOf(b)) return false;
  const campos = Object.keys(a);
  if (campos.length !== Object.keys(b).length) return false;
  for (const campo of campos) if (!igual(a[campo], b[campo])) return false;
  return true;
}

// ---- value (T70) -----------------------------------------------------------

/**
 * O `value` do Titan: o dado e o tipo que ele tinha ao subir. `tipo` é um
 * destes: "nil", "boolean", "integer", "float", "string", "array", "map",
 * "record" e "opcional" — os mesmos nomes do `value_type_name` do Rust.
 *
 *   array    → dado é um Array de Valor;
 *   map      → dado é um Array de pares [Valor, Valor];
 *   record   → dado é { nome, campos: [[nome do campo, Valor], ...] };
 *   opcional → dado é o Valor guardado (o `nil` de um opcional vazio é o
 *              Valor "nil", como no Rust).
 */
export class Valor {
  constructor(tipo, dado) {
    this.tipo = tipo;
    this.dado = dado;
  }
}

export const valor_nil = () => new Valor("nil", null);
export const valor_boolean = (b) => new Valor("boolean", b);
export const valor_integer = (n) => new Valor("integer", n);
export const valor_float = (x) => new Valor("float", x);
export const valor_string = (s) => new Valor("string", s);
export const valor_array = (itens) => new Valor("array", itens);
export const valor_map = (pares) => new Valor("map", pares);
export const valor_record = (nome, campos) => new Valor("record", { nome, campos });
export const valor_opcional = (v) => new Valor("opcional", v);

function igualValor(a, b) {
  if (a.tipo !== b.tipo) return false;
  switch (a.tipo) {
    case "nil":
      return true;
    case "array":
      return igual(a.dado, b.dado);
    case "map":
      return (
        a.dado.length === b.dado.length &&
        a.dado.every(([k, v]) => b.dado.some(([k2, v2]) => igual(k, k2) && igual(v, v2)))
      );
    case "record":
      return a.dado.nome === b.dado.nome && igual(a.dado.campos, b.dado.campos);
    case "opcional":
      return igual(a.dado, b.dado);
    default:
      return a.dado === b.dado;
  }
}

/** O nome Titan do tipo guardado. */
export function value_type_name(v) {
  return v.tipo;
}

function desce(v, esperado) {
  if (v.tipo !== esperado) {
    abortar(`\`value\` não guarda um ${esperado}: guarda um ${v.tipo}`);
  }
  return v.dado;
}

export const value_to_boolean = (v) => desce(v, "boolean");
export const value_to_integer = (v) => desce(v, "integer");
export const value_to_float = (v) => desce(v, "float");
export const value_to_string = (v) => desce(v, "string");

// ---- ponto de entrada ------------------------------------------------------

/**
 * Roda a `main` do programa e termina como o binário Rust: o código de saída
 * é o que a `main` devolveu (cortado em 32 bits, como o `as i32`); um
 * `ErroTitan` vira a mensagem em stderr e código 1. A `main` pode ser
 * assíncrona (T116).
 */
export async function executar(principal, args = processo?.argv?.slice(2) ?? []) {
  let codigo;
  try {
    codigo = (await principal(args)) | 0;
  } catch (erro) {
    if (!(erro instanceof ErroTitan)) throw erro;
    if (processo?.stdout) {
      descarregar();
      processo.stderr.write(erro.message + "\n");
      processo.exitCode = 1;
      return 1;
    }
    console.error(erro.message);
    return 1;
  }
  if (processo?.stdout) {
    descarregar();
    // `exitCode`, e não `process.exit()`: num pipe (POSIX) o que não coube no
    // buffer do pipe fica numa fila assíncrona, e o `exit` a descartaria —
    // a saída sairia cortada quando quem lê é mais lento que o programa. Sem
    // nada mais pendente, o Node termina sozinho depois de esvaziar a fila.
    processo.exitCode = codigo;
  }
  return codigo;
}

// O `{:?}` de uma `&str` no Rust: aspas, os escapes curtos, e `\u{..}` para
// o que não é imprimível ou é marca combinante (Grapheme_Extend).
const NAO_IMPRIMIVEL = /[\p{Cc}\p{Cf}\p{Cs}\p{Co}\p{Cn}\p{Zl}\p{Zp}\p{Zs}\p{Grapheme_Extend}]/u;

export function debug_texto(s) {
  let out = '"';
  for (const c of s) {
    switch (c) {
      case "\0":
        out += "\\0";
        break;
      case "\t":
        out += "\\t";
        break;
      case "\r":
        out += "\\r";
        break;
      case "\n":
        out += "\\n";
        break;
      case "\\":
        out += "\\\\";
        break;
      case '"':
        out += '\\"';
        break;
      default:
        if (c !== " " && NAO_IMPRIMIVEL.test(c)) {
          out += `\\u{${c.codePointAt(0).toString(16)}}`;
        } else {
          out += c;
        }
    }
  }
  return out + '"';
}

// ---- O idioma da página (T184) ----
//
// Quem escolhe o idioma é o servidor (a sessão ou o `Accept-Language`); o
// navegador recebe o escolhido no envelope da tela, ou no `<meta
// name="titan-idioma">` de uma página com ilhas, e desenha com ele. As
// mensagens vêm no código: cada `t("chave", ...)` leva as dela, uma por
// idioma, e a chave que nenhum componente usa não chega aqui.

let idioma_da_pagina = "pt-BR";

/** O idioma da página: `idioma.atual()`. */
export function idioma() {
  return idioma_da_pagina;
}

/** Troca o idioma da página, e o `lang` do documento, se houver um. */
export function define_idioma(novo) {
  if (typeof novo !== "string" || novo === "") return;
  idioma_da_pagina = novo;
  const raiz = globalThis.document?.documentElement;
  if (raiz && raiz.lang !== novo) raiz.lang = novo;
}

/**
 * `t("chave", {...})`: a mensagem do idioma da página, com os valores. O
 * idioma que o programa não tem fica com a primeira, que é a do pt-BR.
 */
export function traduz(mensagens, ...valores) {
  const mensagem = Object.hasOwn(mensagens, idioma_da_pagina) ? mensagens[idioma_da_pagina] : Object.values(mensagens)[0];
  return mensagem(...valores);
}
