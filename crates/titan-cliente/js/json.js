// Capability `json` no alvo JS (T123): o espelho do `titan-json`.
//
// O compromisso é o do oráculo Rust × JS: o mesmo texto na codificação e a
// mesma mensagem (inclusive linha e coluna) no erro de decodificação. Para
// isso este módulo é um **porte** — enxuto, só do que o Titan usa — de quatro
// peças do lado Rust:
//
// - `serde_json` 1.0 sem `float_roundtrip`: o leitor byte a byte, com os
//   mesmos pontos de erro (`error` aponta o último byte lido, `peek_error` o
//   próximo) e o mesmo cálculo de float (significando em u64 vezes uma
//   potência de 10 — não é o arredondamento correto do `Number()`, e o
//   resultado tem de ser o do Rust, bit a bit);
// - o `Deserialize` que o `serde_derive` gera: struct por objeto ou por
//   array, campo repetido, ausente, `default` (o `padrao` da T118), e o enum
//   com etiqueta adjacente (`tipo`/`dados`), inclusive o caso em que `dados`
//   vem antes de `tipo` e é guardado como `Content`;
// - o `serde_path_to_error`, que dá o caminho do erro (só o mais interno
//   conta, e o que é lido de um `Content` não tem caminho próprio);
// - as traduções do `titan-json` (`traduz`, `esperado_pt`, `veio_pt`),
//   copiadas linha a linha, inclusive no que deixam em inglês.
//
// Divergência que fica (ADR 0036): um integer do JSON fora de ±(2^53 − 1)
// para o programa com a mensagem do `nucleo.js`, onde o Rust o aceitaria.
//
// Os tipos chegam descritos pelo código gerado: "nil", "boolean", "integer",
// "float", "string", ["array", T], ["opcional", T], ["map", K, V],
// ["record", () => Classe] e ["enum", () => Classe], com a classe trazendo
// `static $json` (campos e variantes).

import { codifica, float_json } from "./codifica.js";
import { abortar, compara_texto, debug_texto } from "./nucleo.js";

// A codificação está no `codifica.js`, que o navegador baixa sozinho
// quando o programa só codifica (as props de uma ilha num template).
export { codifica, float_json };

function genero(tipo) {
  return typeof tipo === "string" ? tipo : tipo[0];
}

// ---------------------------------------------------------------------------
// Erros

class ErroJson extends Error {
  /** categoria: "sintaxe", "fim" (EOF) ou "dado". */
  constructor(categoria, mensagem, linha = 0, coluna = 0) {
    super(mensagem);
    this.categoria = categoria;
    this.linha = linha;
    this.coluna = coluna;
    /** O caminho do `serde_path_to_error`: o primeiro que for marcado. */
    this.caminho = undefined;
  }
}

const COD = {
  EOF_LISTA: ["fim", "EOF while parsing a list"],
  EOF_OBJETO: ["fim", "EOF while parsing an object"],
  EOF_STRING: ["fim", "EOF while parsing a string"],
  EOF_VALOR: ["fim", "EOF while parsing a value"],
  DOIS_PONTOS: ["sintaxe", "expected `:`"],
  VIRGULA_LISTA: ["sintaxe", "expected `,` or `]`"],
  VIRGULA_OBJETO: ["sintaxe", "expected `,` or `}`"],
  IDENT: ["sintaxe", "expected ident"],
  VALOR: ["sintaxe", "expected value"],
  ASPAS: ["sintaxe", 'expected `"`'],
  ESCAPE: ["sintaxe", "invalid escape"],
  NUMERO: ["sintaxe", "invalid number"],
  FORA_DA_FAIXA: ["sintaxe", "number out of range"],
  CONTROLE: ["sintaxe", "control character (\\u0000-\\u001F) found while parsing a string"],
  CHAVE_TEXTO: ["sintaxe", "key must be a string"],
  CHAVE_NUMERO: ["sintaxe", "invalid value: expected key to be a number in quotes"],
  SURROGATE: ["sintaxe", "lone leading surrogate in hex escape"],
  VIRGULA_SOBRANDO: ["sintaxe", "trailing comma"],
  SOBRA: ["sintaxe", "trailing characters"],
  FIM_HEX: ["sintaxe", "unexpected end of hex escape"],
  RECURSAO: ["sintaxe", "recursion limit exceeded"],
};

function dado(mensagem) {
  return new ErroJson("dado", mensagem);
}

// O que veio (`serde::de::Unexpected`, pelo `JsonUnexpected` do
// `serde_json`: `null` no lugar de "unit value" e o float pelo `zmij`).
const veio = {
  bool: (b) => `boolean \`${b}\``,
  inteiro: (n) => `integer \`${n}\``,
  float: (x) => `floating point \`${float_json(x)}\``,
  texto: (s) => `string ${debug_texto(s)}`,
  unit: () => "null",
  opcao: () => "Option value",
  seq: () => "sequence",
  map: () => "map",
  enum: () => "enum",
  variante_unit: () => "unit variant",
};

function tipo_invalido(inesperado, esperado) {
  return dado(`invalid type: ${inesperado}, expected ${esperado}`);
}

function valor_invalido(inesperado, esperado) {
  return dado(`invalid value: ${inesperado}, expected ${esperado}`);
}

function tamanho_invalido(n, esperado) {
  return dado(`invalid length ${n}, expected ${esperado}`);
}

function campo_ausente(campo) {
  return dado(`missing field \`${campo}\``);
}

function campo_repetido(campo) {
  return dado(`duplicate field \`${campo}\``);
}

function variante_desconhecida(variante, nomes) {
  if (nomes.length === 0) return dado(`unknown variant \`${variante}\`, there are no variants`);
  let um_de;
  if (nomes.length === 1) um_de = `\`${nomes[0]}\``;
  else if (nomes.length === 2) um_de = `\`${nomes[0]}\` or \`${nomes[1]}\``;
  else um_de = "one of " + nomes.map((n) => `\`${n}\``).join(", ");
  return dado(`unknown variant \`${variante}\`, expected ${um_de}`);
}

// ---------------------------------------------------------------------------
// Visitantes (o `serde::de::Visitor`, com os padrões que recusam)

class Visitante {
  constructor(esperado) {
    this.esperado = esperado;
  }
  visit_bool(b) {
    throw tipo_invalido(veio.bool(b), this.esperado);
  }
  visit_i64(n) {
    throw tipo_invalido(veio.inteiro(n), this.esperado);
  }
  visit_u64(n) {
    throw tipo_invalido(veio.inteiro(n), this.esperado);
  }
  visit_f64(x) {
    throw tipo_invalido(veio.float(x), this.esperado);
  }
  visit_str(s) {
    throw tipo_invalido(veio.texto(s), this.esperado);
  }
  visit_unit() {
    throw tipo_invalido(veio.unit(), this.esperado);
  }
  visit_none() {
    throw tipo_invalido(veio.opcao(), this.esperado);
  }
  visit_some() {
    throw tipo_invalido(veio.opcao(), this.esperado);
  }
  visit_seq() {
    throw tipo_invalido(veio.seq(), this.esperado);
  }
  visit_map() {
    throw tipo_invalido(veio.map(), this.esperado);
  }
  visit_enum() {
    throw tipo_invalido(veio.enum(), this.esperado);
  }
}

// ---------------------------------------------------------------------------
// Caminho (`serde_path_to_error`)

/** Marca o erro com o caminho, se nenhum mais interno já o marcou. */
function marca(erro, caminho) {
  if (caminho !== null && erro instanceof ErroJson && erro.caminho === undefined) {
    erro.caminho = caminho;
  }
}

function rastreia(caminho, f) {
  try {
    return f();
  } catch (erro) {
    marca(erro, caminho);
    throw erro;
  }
}

function filho(caminho, segmento) {
  return caminho === null ? null : [...caminho, segmento];
}

/** O caminho no jeito do `titan-json`: `itens[2].preco`. */
function caminho_titan(segmentos) {
  let out = "";
  for (const s of segmentos ?? []) {
    if (s.seq !== undefined) out += `[${s.seq + 1}]`;
    else {
      if (out !== "") out += ".";
      out += s.chave ?? "?";
    }
  }
  return out;
}

// ---------------------------------------------------------------------------
// O leitor (`serde_json::Deserializer<StrRead>`)

const codificador = new TextEncoder();
// `ignoreBOM`: um U+FEFF no começo de um trecho é texto, não marca a descartar.
const decodificador = new TextDecoder("utf-8", { ignoreBOM: true });

const U64_MAX = 18446744073709551615n;
const I64_MAX = 9223372036854775807n;
const I32_MAX = 2147483647;
const I32_MIN = -2147483648;
const POW10 = Array.from({ length: 309 }, (_, i) => Number(`1e${i}`));

const DIGITO = (c) => c >= 0x30 && c <= 0x39;

function estoura(a, b, c) {
  // overflow!(a * 10 + b, c)
  return a >= c / 10n && (a > c / 10n || b > c % 10n);
}

function estoura32(a, b) {
  return a >= Math.trunc(I32_MAX / 10) && (a > Math.trunc(I32_MAX / 10) || b > I32_MAX % 10);
}

class Leitor {
  constructor(texto) {
    this.b = codificador.encode(texto);
    this.i = 0;
    this.restante = 128;
  }

  peek() {
    return this.i < this.b.length ? this.b[this.i] : -1;
  }

  peek0() {
    return this.i < this.b.length ? this.b[this.i] : 0;
  }

  next() {
    return this.i < this.b.length ? this.b[this.i++] : -1;
  }

  posicao(i) {
    let inicio = 0;
    let linhas = 0;
    for (let j = 0; j < i; j++) {
      if (this.b[j] === 0x0a) {
        inicio = j + 1;
        linhas += 1;
      }
    }
    // A linha conta os '\n' antes do início da linha atual (todos acima).
    return [1 + linhas, i - inicio];
  }

  com_posicao(codigo, i) {
    const [categoria, mensagem] = COD[codigo];
    const [linha, coluna] = this.posicao(i);
    return new ErroJson(categoria, mensagem, linha, coluna);
  }

  /** Erro de um byte já lido (`error`). */
  erro(codigo) {
    return this.com_posicao(codigo, this.i);
  }

  /** Erro do byte ainda não lido (`peek_error`). */
  erro_peek(codigo) {
    return this.com_posicao(codigo, Math.min(this.b.length, this.i + 1));
  }

  ws() {
    for (;;) {
      const c = this.peek();
      if (c === 0x20 || c === 0x0a || c === 0x09 || c === 0x0d) this.i++;
      else return c;
    }
  }

  ident(resto) {
    for (const esperado of resto) {
      const c = this.next();
      if (c === -1) throw this.erro("EOF_VALOR");
      if (c !== esperado.charCodeAt(0)) throw this.erro("IDENT");
    }
  }

  /** check_recursion! */
  aninha(f) {
    this.restante -= 1;
    if (this.restante === 0) throw this.erro_peek("RECURSAO");
    try {
      return f();
    } finally {
      this.restante += 1;
    }
  }

  // ---- números -----------------------------------------------------------

  /** Devolve {u64}, {i64} (BigInt) ou {f64}. */
  inteiro(positivo) {
    const c = this.next();
    if (c === -1) throw this.erro("EOF_VALOR");
    if (c === 0x30) {
      if (DIGITO(this.peek0())) throw this.erro_peek("NUMERO");
      return this.numero(positivo, 0n);
    }
    if (c >= 0x31 && c <= 0x39) {
      let s = BigInt(c - 0x30);
      for (;;) {
        const p = this.peek0();
        if (!DIGITO(p)) return this.numero(positivo, s);
        const d = BigInt(p - 0x30);
        if (estoura(s, d, U64_MAX)) return { f64: this.inteiro_longo(positivo, s) };
        this.i++;
        s = s * 10n + d;
      }
    }
    throw this.erro("NUMERO");
  }

  numero(positivo, s) {
    const p = this.peek0();
    if (p === 0x2e) return { f64: this.decimal(positivo, s, 0) };
    if (p === 0x65 || p === 0x45) return { f64: this.expoente(positivo, s, 0) };
    if (positivo) return { u64: s };
    const neg = BigInt.asIntN(64, -BigInt.asIntN(64, s));
    if (neg >= 0n) return { f64: -Number(s) };
    return { i64: neg };
  }

  decimal(positivo, s, antes) {
    this.i++;
    let depois = 0;
    for (;;) {
      const p = this.peek0();
      if (!DIGITO(p)) break;
      const d = BigInt(p - 0x30);
      if (estoura(s, d, U64_MAX)) return this.decimal_estouro(positivo, s, antes + depois);
      this.i++;
      s = s * 10n + d;
      depois -= 1;
    }
    if (depois === 0) {
      if (this.peek() !== -1) throw this.erro_peek("NUMERO");
      throw this.erro_peek("EOF_VALOR");
    }
    const e = antes + depois;
    const p = this.peek0();
    if (p === 0x65 || p === 0x45) return this.expoente(positivo, s, e);
    return this.partes(positivo, s, e);
  }

  expoente(positivo, s, inicial) {
    this.i++;
    let positivo_exp = true;
    const sinal = this.peek0();
    if (sinal === 0x2b) this.i++;
    else if (sinal === 0x2d) {
      this.i++;
      positivo_exp = false;
    }
    const c = this.next();
    if (c === -1) throw this.erro("EOF_VALOR");
    if (!DIGITO(c)) throw this.erro("NUMERO");
    let exp = c - 0x30;
    for (;;) {
      const p = this.peek0();
      if (!DIGITO(p)) break;
      this.i++;
      const d = p - 0x30;
      if (estoura32(exp, d)) return this.expoente_estouro(positivo, s === 0n, positivo_exp);
      exp = exp * 10 + d;
    }
    const final = Math.min(I32_MAX, Math.max(I32_MIN, positivo_exp ? inicial + exp : inicial - exp));
    return this.partes(positivo, s, final);
  }

  expoente_estouro(positivo, zero, positivo_exp) {
    if (!zero && positivo_exp) throw this.erro("FORA_DA_FAIXA");
    while (DIGITO(this.peek0())) this.i++;
    return positivo ? 0 : -0;
  }

  /** `f64_from_parts` sem `float_roundtrip`. */
  partes(positivo, s, e) {
    let f = Number(s);
    for (;;) {
      const a = Math.abs(e);
      if (a <= 308) {
        if (e >= 0) {
          f *= POW10[a];
          if (!Number.isFinite(f)) throw this.erro("FORA_DA_FAIXA");
        } else {
          f /= POW10[a];
        }
        break;
      }
      if (f === 0) break;
      if (e >= 0) throw this.erro("FORA_DA_FAIXA");
      f /= 1e308;
      e += 308;
    }
    return positivo ? f : -f;
  }

  inteiro_longo(positivo, s) {
    let e = 0;
    for (;;) {
      const p = this.peek0();
      if (DIGITO(p)) {
        this.i++;
        e += 1;
      } else if (p === 0x2e) {
        return this.decimal(positivo, s, e);
      } else if (p === 0x65 || p === 0x45) {
        return this.expoente(positivo, s, e);
      } else {
        return this.partes(positivo, s, e);
      }
    }
  }

  decimal_estouro(positivo, s, e) {
    while (DIGITO(this.peek0())) this.i++;
    const p = this.peek0();
    if (p === 0x65 || p === 0x45) return this.expoente(positivo, s, e);
    return this.partes(positivo, s, e);
  }

  // ---- strings -----------------------------------------------------------

  ate_escape() {
    while (this.i < this.b.length) {
      const c = this.b[this.i];
      if (c === 0x22 || c === 0x5c || c < 0x20) return;
      this.i++;
    }
  }

  /** Depois da aspa de abertura; devolve o texto. */
  texto() {
    let partes = "";
    let inicio = this.i;
    for (;;) {
      this.ate_escape();
      if (this.i === this.b.length) throw this.erro("EOF_STRING");
      const c = this.b[this.i];
      if (c === 0x22) {
        partes += decodificador.decode(this.b.subarray(inicio, this.i));
        this.i++;
        return partes;
      }
      if (c === 0x5c) {
        partes += decodificador.decode(this.b.subarray(inicio, this.i));
        this.i++;
        partes += this.escape();
        inicio = this.i;
      } else {
        this.i++;
        throw this.erro("CONTROLE");
      }
    }
  }

  escape() {
    const c = this.next();
    if (c === -1) throw this.erro("EOF_STRING");
    switch (c) {
      case 0x22:
        return '"';
      case 0x5c:
        return "\\";
      case 0x2f:
        return "/";
      case 0x62:
        return "\b";
      case 0x66:
        return "\f";
      case 0x6e:
        return "\n";
      case 0x72:
        return "\r";
      case 0x74:
        return "\t";
      case 0x75:
        return this.escape_unicode();
      default:
        throw this.erro("ESCAPE");
    }
  }

  hex4() {
    if (this.i + 4 <= this.b.length) {
      const t = String.fromCharCode(...this.b.subarray(this.i, this.i + 4));
      this.i += 4;
      if (!/^[0-9a-fA-F]{4}$/.test(t)) throw this.erro("ESCAPE");
      return parseInt(t, 16);
    }
    this.i = this.b.length;
    throw this.erro("EOF_STRING");
  }

  peek_ou_fim() {
    const c = this.peek();
    if (c === -1) throw this.erro("EOF_STRING");
    return c;
  }

  escape_unicode() {
    const n = this.hex4();
    if (n >= 0xdc00 && n <= 0xdfff) throw this.erro("SURROGATE");
    if (n < 0xd800 || n > 0xdbff) return String.fromCodePoint(n);
    if (this.peek_ou_fim() !== 0x5c) {
      this.i++;
      throw this.erro("FIM_HEX");
    }
    this.i++;
    if (this.peek_ou_fim() !== 0x75) {
      this.i++;
      throw this.erro("FIM_HEX");
    }
    this.i++;
    const n2 = this.hex4();
    if (n2 < 0xdc00 || n2 > 0xdfff) throw this.erro("SURROGATE");
    return String.fromCodePoint((((n - 0xd800) << 10) | (n2 - 0xdc00)) + 0x10000);
  }

  ignora_texto() {
    for (;;) {
      this.ate_escape();
      if (this.i === this.b.length) throw this.erro("EOF_STRING");
      const c = this.b[this.i];
      if (c === 0x22) {
        this.i++;
        return;
      }
      if (c === 0x5c) {
        this.i++;
        const e = this.next();
        if (e === -1) throw this.erro("EOF_STRING");
        if (e === 0x75) this.hex4();
        else if (!'"\\/bfnrt'.includes(String.fromCharCode(e))) throw this.erro("ESCAPE");
      } else {
        throw this.erro("CONTROLE");
      }
    }
  }

  // ---- ignore_value ------------------------------------------------------

  ignora_inteiro() {
    const c = this.next() === -1 ? 0 : this.b[this.i - 1];
    if (c === 0x30) {
      if (DIGITO(this.peek0())) throw this.erro_peek("NUMERO");
    } else if (c >= 0x31 && c <= 0x39) {
      while (DIGITO(this.peek0())) this.i++;
    } else {
      throw this.erro("NUMERO");
    }
    const p = this.peek0();
    if (p === 0x2e) this.ignora_decimal();
    else if (p === 0x65 || p === 0x45) this.ignora_expoente();
  }

  ignora_decimal() {
    this.i++;
    let algum = false;
    while (DIGITO(this.peek0())) {
      this.i++;
      algum = true;
    }
    if (!algum) throw this.erro_peek("NUMERO");
    const p = this.peek0();
    if (p === 0x65 || p === 0x45) this.ignora_expoente();
  }

  ignora_expoente() {
    this.i++;
    const s = this.peek0();
    if (s === 0x2b || s === 0x2d) this.i++;
    const c = this.next();
    if (!DIGITO(c === -1 ? 0 : c)) throw this.erro("NUMERO");
    while (DIGITO(this.peek0())) this.i++;
  }

  ignora_valor() {
    const pilha = [];
    let envolvente = null;
    for (;;) {
      const p = this.ws();
      if (p === -1) throw this.erro_peek("EOF_VALOR");
      let quadro = null;
      if (p === 0x6e) {
        this.i++;
        this.ident("ull");
      } else if (p === 0x74) {
        this.i++;
        this.ident("rue");
      } else if (p === 0x66) {
        this.i++;
        this.ident("alse");
      } else if (p === 0x2d) {
        this.i++;
        this.ignora_inteiro();
      } else if (DIGITO(p)) {
        this.ignora_inteiro();
      } else if (p === 0x22) {
        this.i++;
        this.ignora_texto();
      } else if (p === 0x5b || p === 0x7b) {
        if (envolvente !== null) pilha.push(envolvente);
        envolvente = null;
        this.i++;
        quadro = p;
      } else {
        throw this.erro_peek("VALOR");
      }

      let aceita_virgula;
      if (quadro !== null) {
        aceita_virgula = false;
      } else if (envolvente !== null) {
        quadro = envolvente;
        envolvente = null;
        aceita_virgula = true;
      } else {
        return;
      }

      for (;;) {
        const q = this.ws();
        if (q === 0x2c && aceita_virgula) {
          this.i++;
          break;
        } else if ((q === 0x5d && quadro === 0x5b) || (q === 0x7d && quadro === 0x7b)) {
          // fecha o quadro
        } else if (q !== -1) {
          if (aceita_virgula) {
            throw this.erro_peek(quadro === 0x5b ? "VIRGULA_LISTA" : "VIRGULA_OBJETO");
          }
          break;
        } else {
          throw this.erro_peek(quadro === 0x5b ? "EOF_LISTA" : "EOF_OBJETO");
        }
        this.i++;
        if (pilha.length === 0) return;
        quadro = pilha.pop();
        aceita_virgula = true;
      }

      if (quadro === 0x7b) {
        const q = this.ws();
        if (q === 0x22) this.i++;
        else if (q !== -1) throw this.erro_peek("CHAVE_TEXTO");
        else throw this.erro_peek("EOF_OBJETO");
        this.ignora_texto();
        const r = this.ws();
        if (r === 0x3a) this.i++;
        else if (r !== -1) throw this.erro_peek("DOIS_PONTOS");
        else throw this.erro_peek("EOF_OBJETO");
      }
      envolvente = quadro;
    }
  }

  // ---- peek_invalid_type -------------------------------------------------

  tipo_errado(visitante) {
    const c = this.peek0();
    let erro;
    if (c === 0x6e) {
      this.i++;
      this.ident("ull");
      erro = tipo_invalido(veio.unit(), visitante.esperado);
    } else if (c === 0x74) {
      this.i++;
      this.ident("rue");
      erro = tipo_invalido(veio.bool(true), visitante.esperado);
    } else if (c === 0x66) {
      this.i++;
      this.ident("alse");
      erro = tipo_invalido(veio.bool(false), visitante.esperado);
    } else if (c === 0x2d) {
      this.i++;
      erro = tipo_invalido(numero_inesperado(this.inteiro(false)), visitante.esperado);
    } else if (DIGITO(c)) {
      erro = tipo_invalido(numero_inesperado(this.inteiro(true)), visitante.esperado);
    } else if (c === 0x22) {
      this.i++;
      erro = tipo_invalido(veio.texto(this.texto()), visitante.esperado);
    } else if (c === 0x5b) {
      erro = tipo_invalido(veio.seq(), visitante.esperado);
    } else if (c === 0x7b) {
      erro = tipo_invalido(veio.map(), visitante.esperado);
    } else {
      throw this.erro_peek("VALOR");
    }
    return erro;
  }
}

function numero_inesperado(n) {
  if ("f64" in n) return veio.float(n.f64);
  return veio.inteiro("u64" in n ? n.u64 : n.i64);
}

function visita_numero(n, visitante) {
  if ("f64" in n) return visitante.visit_f64(n.f64);
  if ("u64" in n) return visitante.visit_u64(n.u64);
  return visitante.visit_i64(n.i64);
}

// ---------------------------------------------------------------------------
// Fonte 1: o texto JSON, lido aos poucos

class DeJson {
  constructor(leitor, caminho) {
    this.l = leitor;
    this.caminho = caminho;
  }

  com(caminho) {
    return new DeJson(this.l, caminho);
  }

  inicio() {
    const p = this.l.ws();
    if (p === -1) throw this.l.erro_peek("EOF_VALOR");
    return p;
  }

  any(v) {
    const l = this.l;
    const p = this.inicio();
    if (p === 0x6e) {
      l.i++;
      l.ident("ull");
      return v.visit_unit();
    }
    if (p === 0x74) {
      l.i++;
      l.ident("rue");
      return v.visit_bool(true);
    }
    if (p === 0x66) {
      l.i++;
      l.ident("alse");
      return v.visit_bool(false);
    }
    if (p === 0x2d) {
      l.i++;
      return visita_numero(l.inteiro(false), v);
    }
    if (DIGITO(p)) return visita_numero(l.inteiro(true), v);
    if (p === 0x22) {
      l.i++;
      return v.visit_str(l.texto());
    }
    if (p === 0x5b) return this.lista(v);
    if (p === 0x7b) return this.objeto(v);
    throw l.erro_peek("VALOR");
  }

  lista(v) {
    const ret = this.l.aninha(() => {
      this.l.i++;
      return v.visit_seq(new SeqJson(this));
    });
    this.fim_lista();
    return ret;
  }

  objeto(v) {
    const ret = this.l.aninha(() => {
      this.l.i++;
      return v.visit_map(new MapJson(this));
    });
    this.fim_objeto();
    return ret;
  }

  fim_lista() {
    const l = this.l;
    const p = l.ws();
    if (p === 0x5d) {
      l.i++;
      return;
    }
    if (p === 0x2c) {
      l.i++;
      if (l.ws() === 0x5d) throw l.erro_peek("VIRGULA_SOBRANDO");
      throw l.erro_peek("SOBRA");
    }
    if (p !== -1) throw l.erro_peek("SOBRA");
    throw l.erro_peek("EOF_LISTA");
  }

  fim_objeto() {
    const l = this.l;
    const p = l.ws();
    if (p === 0x7d) {
      l.i++;
      return;
    }
    if (p === 0x2c) throw l.erro_peek("VIRGULA_SOBRANDO");
    if (p !== -1) throw l.erro_peek("SOBRA");
    throw l.erro_peek("EOF_OBJETO");
  }

  bool(v) {
    const p = this.inicio();
    if (p === 0x74) {
      this.l.i++;
      this.l.ident("rue");
      return v.visit_bool(true);
    }
    if (p === 0x66) {
      this.l.i++;
      this.l.ident("alse");
      return v.visit_bool(false);
    }
    throw this.l.tipo_errado(v);
  }

  numero(v) {
    const p = this.inicio();
    if (p === 0x2d) {
      this.l.i++;
      return visita_numero(this.l.inteiro(false), v);
    }
    if (DIGITO(p)) return visita_numero(this.l.inteiro(true), v);
    throw this.l.tipo_errado(v);
  }

  i64(v) {
    return this.numero(v);
  }

  f64(v) {
    return this.numero(v);
  }

  str(v) {
    const p = this.inicio();
    if (p === 0x22) {
      this.l.i++;
      return v.visit_str(this.l.texto());
    }
    throw this.l.tipo_errado(v);
  }

  identificador(v) {
    return this.str(v);
  }

  unit(v) {
    const p = this.inicio();
    if (p === 0x6e) {
      this.l.i++;
      this.l.ident("ull");
      return v.visit_unit();
    }
    throw this.l.tipo_errado(v);
  }

  opcao(v) {
    if (this.l.ws() === 0x6e) {
      this.l.i++;
      this.l.ident("ull");
      return v.visit_none();
    }
    return v.visit_some(this);
  }

  seq(v) {
    const p = this.inicio();
    if (p === 0x5b) return this.lista(v);
    throw this.l.tipo_errado(v);
  }

  map(v) {
    const p = this.inicio();
    if (p === 0x7b) return this.objeto(v);
    throw this.l.tipo_errado(v);
  }

  struct(v) {
    const p = this.inicio();
    if (p === 0x5b) return this.lista(v);
    if (p === 0x7b) return this.objeto(v);
    throw this.l.tipo_errado(v);
  }

  /** `deserialize_enum` (só o valor de `tipo` passa por aqui). */
  enum(v) {
    const l = this.l;
    const p = l.ws();
    if (p === 0x7b) {
      const valor = l.aninha(() => {
        l.i++;
        return v.visit_enum(new VarianteJson(this, false));
      });
      const q = l.ws();
      if (q === 0x7d) {
        l.i++;
        return valor;
      }
      if (q !== -1) throw l.erro("VALOR");
      throw l.erro("EOF_OBJETO");
    }
    if (p === 0x22) return v.visit_enum(new VarianteJson(this, true));
    if (p !== -1) throw l.erro_peek("VALOR");
    throw l.erro_peek("EOF_VALOR");
  }

  ignorado() {
    this.l.ignora_valor();
    return null;
  }
}

class SeqJson {
  constructor(de) {
    this.de = de;
    this.primeiro = true;
    this.indice = 0;
  }

  /** `next_element_seed`: `semente(de)` ou `undefined` no fim. */
  proximo(semente) {
    const l = this.de.l;
    const pai = this.de.caminho;
    const caminho = filho(pai, { seq: this.indice });
    this.indice += 1;
    return rastreia(pai, () => {
      const p = l.ws();
      if (p === -1) throw l.erro_peek("EOF_LISTA");
      if (p === 0x5d) return undefined;
      if (this.primeiro) {
        this.primeiro = false;
      } else if (p === 0x2c) {
        l.i++;
        const q = l.ws();
        if (q === 0x5d) throw l.erro_peek("VIRGULA_SOBRANDO");
        if (q === -1) throw l.erro_peek("EOF_VALOR");
      } else {
        throw l.erro_peek("VIRGULA_LISTA");
      }
      const de = this.de.com(caminho);
      return { valor: rastreia(caminho, () => semente(de)) };
    });
  }
}

class MapJson {
  constructor(de) {
    this.de = de;
    this.primeiro = true;
    this.chave = undefined;
  }

  /** `next_key_seed`: `{valor}` ou `undefined` no fim. */
  proxima_chave(semente) {
    const l = this.de.l;
    const pai = this.de.caminho;
    const captura = { chave: undefined };
    try {
      const p = l.ws();
      if (p === -1) throw l.erro_peek("EOF_OBJETO");
      if (p === 0x7d) return undefined;
      if (this.primeiro) {
        this.primeiro = false;
        if (p !== 0x22) throw l.erro_peek("CHAVE_TEXTO");
      } else if (p === 0x2c) {
        l.i++;
        const q = l.ws();
        if (q === 0x7d) throw l.erro_peek("VIRGULA_SOBRANDO");
        if (q === -1) throw l.erro_peek("EOF_VALOR");
        if (q !== 0x22) throw l.erro_peek("CHAVE_TEXTO");
      } else {
        throw l.erro_peek("VIRGULA_OBJETO");
      }
      const valor = semente(new ChaveJson(l, captura));
      this.chave = captura.chave;
      return { valor };
    } catch (erro) {
      marca(erro, filho(pai, { chave: captura.chave }));
      throw erro;
    }
  }

  /** `next_value_seed`. */
  proximo_valor(semente) {
    const l = this.de.l;
    const pai = this.de.caminho;
    const caminho = filho(pai, { chave: this.chave });
    this.chave = undefined;
    return rastreia(pai, () => {
      const p = l.ws();
      if (p === 0x3a) l.i++;
      else if (p !== -1) throw l.erro_peek("DOIS_PONTOS");
      else throw l.erro_peek("EOF_OBJETO");
      const de = this.de.com(caminho);
      return rastreia(caminho, () => semente(de));
    });
  }
}

/** A chave de um objeto (`MapKey`). `captura` é o `CaptureKey`. */
class ChaveJson {
  constructor(leitor, captura) {
    this.l = leitor;
    this.captura = captura;
  }

  str(v) {
    this.l.i++;
    const s = this.l.texto();
    this.captura.chave = s;
    return v.visit_str(s);
  }

  identificador(v) {
    return this.str(v);
  }

  any(v) {
    return this.str(v);
  }

  /** Chave numérica: o número entre aspas. */
  numero(v) {
    const l = this.l;
    l.i++;
    const c = l.peek();
    if (!(DIGITO(c) || c === 0x2d)) throw l.erro("CHAVE_NUMERO");
    const p = l.ws();
    let n;
    if (p === -1) throw l.erro_peek("EOF_VALOR");
    if (p === 0x2d) {
      l.i++;
      n = l.inteiro(false);
    } else if (DIGITO(p)) {
      n = l.inteiro(true);
    } else {
      throw l.tipo_errado(v);
    }
    if (!("f64" in n)) this.captura.chave = String("u64" in n ? n.u64 : n.i64);
    const valor = visita_numero(n, v);
    if (l.peek() === 0x22) l.i++;
    else throw l.erro_peek("ASPAS");
    return valor;
  }

  i64(v) {
    return this.numero(v);
  }
}

/** `VariantAccess` (`{"V": null}`) e `UnitVariantAccess` (`"V"`). */
class VarianteJson {
  constructor(de, so_nome) {
    this.de = de;
    this.so_nome = so_nome;
    this.caminho = de.caminho;
  }

  variante(semente) {
    if (this.so_nome) return semente(this.de);
    // `{"V": ...}`: o nome da variante é lido como uma chave (`MapKey`).
    const l = this.de.l;
    const p = l.ws();
    if (p === 0x7d) throw l.erro_peek("VALOR");
    if (p === -1) throw l.erro_peek("EOF_OBJETO");
    if (p !== 0x22) throw l.erro_peek("CHAVE_TEXTO");
    const variante = semente(new ChaveJson(l, { chave: undefined }));
    const q = l.ws();
    if (q === 0x3a) l.i++;
    else if (q !== -1) throw l.erro_peek("DOIS_PONTOS");
    else throw l.erro_peek("EOF_OBJETO");
    return variante;
  }

  unit_variant() {
    if (this.so_nome) return;
    this.de.unit(new VUnit());
  }
}

// ---------------------------------------------------------------------------
// Fonte 2: um `Content` já lido (o `dados` que veio antes do `tipo`)

class ConteudoVisitante extends Visitante {
  constructor() {
    super("any value");
  }
  visit_bool(b) {
    return { k: "bool", v: b };
  }
  visit_i64(n) {
    return { k: "i64", v: n };
  }
  visit_u64(n) {
    return { k: "u64", v: n };
  }
  visit_f64(x) {
    return { k: "f64", v: x };
  }
  visit_str(s) {
    return { k: "str", v: s };
  }
  visit_unit() {
    return { k: "unit" };
  }
  visit_seq(acesso) {
    const itens = [];
    for (;;) {
      const r = acesso.proximo((de) => de.any(new ConteudoVisitante()));
      if (r === undefined) return { k: "seq", v: itens };
      itens.push(r.valor);
    }
  }
  visit_map(acesso) {
    const pares = [];
    for (;;) {
      const k = acesso.proxima_chave((de) => de.any(new ConteudoVisitante()));
      if (k === undefined) return { k: "map", v: pares };
      const x = acesso.proximo_valor((de) => de.any(new ConteudoVisitante()));
      pares.push([k.valor, x]);
    }
  }
}

function conteudo_inesperado(c) {
  switch (c.k) {
    case "bool":
      return veio.bool(c.v);
    case "i64":
    case "u64":
      return veio.inteiro(c.v);
    case "f64":
      return veio.float(c.v);
    case "str":
      return veio.texto(c.v);
    case "unit":
      return veio.unit();
    case "seq":
      return veio.seq();
    default:
      return veio.map();
  }
}

class DeConteudo {
  constructor(c) {
    this.c = c;
    this.caminho = null;
  }

  com() {
    return this;
  }

  errado(v) {
    return tipo_invalido(conteudo_inesperado(this.c), v.esperado);
  }

  any(v) {
    const c = this.c;
    switch (c.k) {
      case "unit":
        return v.visit_unit();
      case "bool":
        return v.visit_bool(c.v);
      case "u64":
        return v.visit_u64(c.v);
      case "i64":
        return v.visit_i64(c.v);
      case "f64":
        return v.visit_f64(c.v);
      case "str":
        return v.visit_str(c.v);
      case "seq":
        return visita_seq_conteudo(c.v, v);
      default:
        return visita_map_conteudo(c.v, v);
    }
  }

  bool(v) {
    if (this.c.k === "bool") return v.visit_bool(this.c.v);
    throw this.errado(v);
  }

  i64(v) {
    if (this.c.k === "u64") return v.visit_u64(this.c.v);
    if (this.c.k === "i64") return v.visit_i64(this.c.v);
    throw this.errado(v);
  }

  f64(v) {
    if (this.c.k === "f64") return v.visit_f64(this.c.v);
    return this.i64(v);
  }

  str(v) {
    if (this.c.k === "str") return v.visit_str(this.c.v);
    throw this.errado(v);
  }

  identificador(v) {
    if (this.c.k === "str") return v.visit_str(this.c.v);
    if (this.c.k === "u64") return v.visit_u64(this.c.v);
    throw this.errado(v);
  }

  unit(v) {
    if (this.c.k === "unit" || (this.c.k === "map" && this.c.v.length === 0)) {
      return v.visit_unit();
    }
    throw this.errado(v);
  }

  opcao(v) {
    if (this.c.k === "unit") return v.visit_unit();
    return v.visit_some(this);
  }

  seq(v) {
    if (this.c.k === "seq") return visita_seq_conteudo(this.c.v, v);
    throw this.errado(v);
  }

  map(v) {
    if (this.c.k === "map") return visita_map_conteudo(this.c.v, v);
    throw this.errado(v);
  }

  struct(v) {
    if (this.c.k === "seq") return visita_seq_conteudo(this.c.v, v);
    if (this.c.k === "map") return visita_map_conteudo(this.c.v, v);
    throw this.errado(v);
  }

  enum(v) {
    let nome;
    let valor;
    if (this.c.k === "map") {
      if (this.c.v.length !== 1) throw valor_invalido(veio.map(), "map with a single key");
      [nome, valor] = this.c.v[0];
    } else if (this.c.k === "str") {
      nome = this.c;
    } else {
      throw tipo_invalido(conteudo_inesperado(this.c), "string or map");
    }
    return v.visit_enum({
      variante: (semente) => semente(new DeConteudo(nome)),
      unit_variant: () => {
        if (valor !== undefined) new DeConteudo(valor).unit(new VUnit());
      },
    });
  }

  ignorado() {
    return null;
  }
}

function visita_seq_conteudo(itens, v) {
  let i = 0;
  const acesso = {
    proximo: (semente) => {
      if (i >= itens.length) return undefined;
      const c = itens[i++];
      return { valor: semente(new DeConteudo(c)) };
    },
  };
  const ret = v.visit_seq(acesso);
  const resto = itens.length - i;
  if (resto !== 0) {
    throw tamanho_invalido(i + resto, i === 1 ? "1 element in sequence" : `${i} elements in sequence`);
  }
  return ret;
}

function visita_map_conteudo(pares, v) {
  let i = 0;
  let pendente;
  const acesso = {
    proxima_chave: (semente) => {
      if (i >= pares.length) return undefined;
      const [k, x] = pares[i++];
      pendente = x;
      return { valor: semente(new DeConteudo(k)) };
    },
    proximo_valor: (semente) => semente(new DeConteudo(pendente)),
  };
  const ret = v.visit_map(acesso);
  const resto = pares.length - i;
  if (resto !== 0) {
    throw tamanho_invalido(i + resto, i === 1 ? "1 element in map" : `${i} elements in map`);
  }
  return ret;
}

// ---------------------------------------------------------------------------
// Os `Deserialize` de cada tipo Titan

/** Lê um valor de `tipo` da fonte `de` (que carrega o próprio caminho). */
function le(tipo, de) {
  return rastreia(de.caminho, () => le_sem_rastro(tipo, de));
}

function le_sem_rastro(tipo, de) {
  switch (genero(tipo)) {
    case "nil":
      return de.unit(new VUnit());
    case "boolean":
      return de.bool(new VBool());
    case "integer":
      return de.i64(new VI64(de.caminho));
    case "float":
      return de.f64(new VF64());
    case "string":
      return de.str(new VTexto());
    case "decimal":
      // T146: o descritor traz o leitor (`dec_le` do `decimal.js`), para o
      // `json.js` não carregar o decimal em quem não o usa.
      return de.str(new VLido('um decimal em texto ("32.90")', tipo[1]));
    case "data":
      // T147: idem, com o leitor do `datas.js`.
      return de.str(new VLido('uma data em texto ("2026-12-11")', tipo[1]));
    case "data_hora":
      return de.str(new VLido('uma data e hora em texto ("2026-12-11T13:45:00Z")', tipo[1]));
    case "opcional":
      return de.opcao(new VOpcao(tipo[1]));
    case "relacao": {
      // T148: como o `Option<T>` do Rust; `null` é a não carregada.
      const v = de.opcao(new VOpcao(tipo[1]));
      return v === null ? undefined : v;
    }
    case "array":
      return de.seq(new VArray(tipo[1]));
    case "map":
      return de.map(new VMap(tipo[1], tipo[2], de.caminho));
    case "record":
      return de.struct(new VRecord(tipo[1]()));
    case "enum":
      return de.struct(new VEnum(tipo[1]()));
    default:
      throw dado(`tipo sem forma JSON (${String(tipo)})`);
  }
}

class VUnit extends Visitante {
  constructor() {
    super("unit");
  }
  visit_unit() {
    return null;
  }
}

class VBool extends Visitante {
  constructor() {
    super("a boolean");
  }
  visit_bool(b) {
    return b;
  }
}

class VI64 extends Visitante {
  /** `caminho`: onde está o número; `chave`: o número é a chave de um map. */
  constructor(caminho = null, chave = false) {
    super("i64");
    this.caminho = caminho;
    this.chave = chave;
  }
  onde(n) {
    return this.chave ? filho(this.caminho, { chave: String(n) }) : this.caminho;
  }
  visit_i64(n) {
    return para_number(n, this.onde(n));
  }
  visit_u64(n) {
    if (n > I64_MAX) throw valor_invalido(veio.inteiro(n), this.esperado);
    return para_number(n, this.onde(n));
  }
}

// Um integer além de ±(2^53 − 1): o Rust aceitaria, o `Number` não guarda o
// valor exato (ADR 0036). Vira erro de dado com o caminho do campo, mas só
// no fim: para o Rust o número é válido, e um erro adiante no texto tem de
// sair igual nos dois alvos. Até lá a leitura segue com o valor aproximado.
const LIMITE = BigInt(Number.MAX_SAFE_INTEGER);
let excedente = null;

function para_number(n, caminho) {
  if ((n > LIMITE || n < -LIMITE) && excedente === null) {
    excedente = dado(`o integer ${n} passa de ±${LIMITE}, o maior inteiro exato no JavaScript`);
    excedente.caminho = caminho ?? [];
  }
  return Number(n);
}

class VF64 extends Visitante {
  constructor() {
    super("f64");
  }
  visit_i64(n) {
    return Number(n);
  }
  visit_u64(n) {
    return Number(n);
  }
  visit_f64(x) {
    return x;
  }
}

class VTexto extends Visitante {
  constructor() {
    super("a string");
  }
  visit_str(s) {
    return s;
  }
}

/** Um valor que viaja como string e tem leitor próprio: `decimal` (T146), `data` e `data_hora` (T147). */
class VLido extends Visitante {
  constructor(esperado, le) {
    super(esperado);
    this.le = le;
  }
  visit_str(s) {
    const lido = this.le(s);
    if (lido.erro !== undefined) throw valor_invalido(veio.texto(s), this.esperado);
    return lido.valor;
  }
}

class VOpcao extends Visitante {
  constructor(tipo) {
    super("option");
    this.tipo = tipo;
  }
  visit_none() {
    return null;
  }
  visit_unit() {
    return null;
  }
  visit_some(de) {
    return le(this.tipo, de);
  }
}

class VArray extends Visitante {
  constructor(tipo) {
    super("a sequence");
    this.tipo = tipo;
  }
  visit_seq(acesso) {
    const itens = [];
    for (;;) {
      const r = acesso.proximo((de) => le(this.tipo, de));
      if (r === undefined) return itens;
      itens.push(r.valor);
    }
  }
}

class VMap extends Visitante {
  constructor(chave, valor, caminho) {
    super("a map");
    this.chave = chave;
    this.valor = valor;
    this.caminho = caminho;
  }
  visit_map(acesso) {
    const m = new Map();
    for (;;) {
      const k = acesso.proxima_chave((de) =>
        genero(this.chave) === "integer"
          ? de.i64(new VI64(this.caminho, true))
          : de.str(new VTexto()),
      );
      if (k === undefined) return m;
      const x = acesso.proximo_valor((de) => le(this.valor, de));
      m.set(k.valor, x);
    }
  }
}

/** Uma chave que casa com um nome da lista, ou `null` (o `__ignore`). */
class VNomeDeCampo extends Visitante {
  constructor(nomes) {
    super("field identifier");
    this.nomes = nomes;
  }
  visit_str(s) {
    const i = this.nomes.indexOf(s);
    return i === -1 ? null : i;
  }
}

class VRecord extends Visitante {
  constructor(classe) {
    const d = classe.$json;
    super(`struct ${d.nome}`);
    this.classe = classe;
    this.d = d;
  }

  constroi(valores) {
    const c = {};
    this.d.campos.forEach(([, prop], i) => {
      c[prop] = valores[i];
    });
    return new this.classe(c);
  }

  visit_seq(acesso) {
    const n = this.d.campos.length;
    const esperado = `${this.esperado} with ${n} element${n === 1 ? "" : "s"}`;
    const valores = this.d.campos.map(([, , tipo, padrao], i) => {
      const r = acesso.proximo((de) => le(tipo, de));
      if (r !== undefined) return r.valor;
      if (padrao !== null) return padrao();
      throw tamanho_invalido(i, esperado);
    });
    return this.constroi(valores);
  }

  visit_map(acesso) {
    const campos = this.d.campos;
    const nomes = campos.map(([nome]) => nome);
    const valores = new Array(campos.length);
    const lidos = new Array(campos.length).fill(false);
    for (;;) {
      const k = acesso.proxima_chave((de) => de.identificador(new VNomeDeCampo(nomes)));
      if (k === undefined) break;
      const i = k.valor;
      if (i === null) {
        acesso.proximo_valor((de) => de.ignorado());
        continue;
      }
      if (lidos[i]) throw campo_repetido(nomes[i]);
      valores[i] = acesso.proximo_valor((de) => le(campos[i][2], de));
      lidos[i] = true;
    }
    campos.forEach(([nome, , tipo, padrao], i) => {
      if (lidos[i]) return;
      if (padrao !== null) valores[i] = padrao();
      else if (genero(tipo) === "opcional") valores[i] = null;
      else throw campo_ausente(nome);
    });
    return this.constroi(valores);
  }
}

/** O nome da variante (`__Field` do enum). */
class VNomeDeVariante extends Visitante {
  constructor(nomes) {
    super("variant identifier");
    this.nomes = nomes;
  }
  visit_str(s) {
    const i = this.nomes.indexOf(s);
    if (i === -1) throw variante_desconhecida(s, this.nomes);
    return i;
  }
  visit_u64(n) {
    if (n < BigInt(this.nomes.length)) return Number(n);
    throw valor_invalido(veio.inteiro(n), `variant index 0 <= i < ${this.nomes.length}`);
  }
}

/** `AdjacentlyTaggedEnumVariantVisitor`: o valor de `tipo`. */
class VEtiqueta extends Visitante {
  constructor(d) {
    super(`variant of enum ${d.nome}`);
    this.nomes = d.variantes.map(([n]) => n);
  }
  visit_enum(acesso) {
    const i = acesso.variante((de) => de.identificador(new VNomeDeVariante(this.nomes)));
    // Erro no valor de `{"Variante": ...}` aponta a variante (`WrapVariant`).
    try {
      acesso.unit_variant();
    } catch (erro) {
      marca(erro, filho(acesso.caminho ?? null, { chave: this.nomes[i] }));
      throw erro;
    }
    return i;
  }
}

/** A chave de um objeto de enum: "tipo", "dados" ou outra. */
class VChaveDeEnum extends Visitante {
  constructor() {
    super("field identifier");
  }
  visit_str(s) {
    if (s === "tipo") return "tipo";
    if (s === "dados") return "dados";
    return "outra";
  }
}

class VEnum extends Visitante {
  constructor(classe) {
    const d = classe.$json;
    super(`adjacently tagged enum ${d.nome}`);
    this.classe = classe;
    this.d = d;
  }

  /** O `__Seed`: os dados da variante `i`, lidos de `de`. */
  dados(i, de) {
    const [nome, tipos] = this.d.variantes[i];
    const E = this.d.nome;
    if (tipos.length === 0) {
      de.any(new VVarianteVazia(E, nome));
      return new this.classe(nome, []);
    }
    if (tipos.length === 1) return new this.classe(nome, [le(tipos[0], de)]);
    return new this.classe(nome, de.seq(new VTupla(E, nome, tipos)));
  }

  proxima_relevante(acesso) {
    for (;;) {
      const k = acesso.proxima_chave((de) => de.identificador(new VChaveDeEnum()));
      if (k === undefined) return undefined;
      if (k.valor !== "outra") return k.valor;
      acesso.proximo_valor((de) => de.ignorado());
    }
  }

  restantes(acesso, ret) {
    const k = this.proxima_relevante(acesso);
    if (k === "tipo") throw campo_repetido("tipo");
    if (k === "dados") throw campo_repetido("dados");
    return ret;
  }

  etiqueta(acesso) {
    return acesso.proximo_valor((de) => de.enum(new VEtiqueta(this.d)));
  }

  visit_map(acesso) {
    const primeira = this.proxima_relevante(acesso);
    if (primeira === "tipo") {
      const i = this.etiqueta(acesso);
      const segunda = this.proxima_relevante(acesso);
      if (segunda === "tipo") throw campo_repetido("tipo");
      if (segunda === "dados") {
        const ret = acesso.proximo_valor((de) => this.dados(i, de));
        return this.restantes(acesso, ret);
      }
      // Sem `dados`: a variante sem campo está pronta; a de um campo
      // opcional vira `nil` (o `missing_field` do serde); o resto é erro.
      const [nome, tipos] = this.d.variantes[i];
      if (tipos.length === 0) return new this.classe(nome, []);
      if (tipos.length === 1 && genero(tipos[0]) === "opcional") {
        return new this.classe(nome, [null]);
      }
      throw campo_ausente("dados");
    }
    if (primeira === "dados") {
      const conteudo = acesso.proximo_valor((de) => de.any(new ConteudoVisitante()));
      const segunda = this.proxima_relevante(acesso);
      if (segunda === "tipo") {
        const i = this.etiqueta(acesso);
        const ret = this.dados(i, new DeConteudo(conteudo));
        return this.restantes(acesso, ret);
      }
      if (segunda === "dados") throw campo_repetido("dados");
      throw campo_ausente("tipo");
    }
    throw campo_ausente("tipo");
  }

  visit_seq(acesso) {
    const nomes = this.d.variantes.map(([n]) => n);
    const r = acesso.proximo((de) => de.identificador(new VNomeDeVariante(nomes)));
    if (r === undefined) throw tamanho_invalido(0, this.esperado);
    const s = acesso.proximo((de) => this.dados(r.valor, de));
    if (s === undefined) throw tamanho_invalido(1, this.esperado);
    return s.valor;
  }
}

class VVarianteVazia extends Visitante {
  constructor(E, V) {
    super(`unit variant ${E}::${V}`);
  }
  visit_unit() {
    return null;
  }
  visit_none() {
    return null;
  }
}

class VTupla extends Visitante {
  constructor(E, V, tipos) {
    super(`tuple variant ${E}::${V}`);
    this.tipos = tipos;
  }
  visit_seq(acesso) {
    const n = this.tipos.length;
    const esperado = `${this.esperado} with ${n} element${n === 1 ? "" : "s"}`;
    return this.tipos.map((tipo, i) => {
      const r = acesso.proximo((de) => le(tipo, de));
      if (r === undefined) throw tamanho_invalido(i, esperado);
      return r.valor;
    });
  }
}

// ---------------------------------------------------------------------------
// decodifica + as traduções do titan-json

/** `json.decodifica(s) as T`. Falível: lança `ErroTitan` com a mensagem. */
export function decodifica(tipo, texto) {
  // Um `padrao` pode chamar `json.decodifica` no meio da leitura.
  const anterior = excedente;
  excedente = null;
  try {
    const leitor = new Leitor(texto);
    let valor;
    try {
      valor = le(tipo, new DeJson(leitor, []));
    } catch (erro) {
      if (!(erro instanceof ErroJson)) throw erro;
      abortar(traduz(erro, caminho_titan(erro.caminho)));
    }
    const p = leitor.ws();
    if (p !== -1) abortar(traduz(leitor.erro_peek("SOBRA"), ""));
    if (excedente !== null) abortar(traduz(excedente, caminho_titan(excedente.caminho)));
    return valor;
  } finally {
    excedente = anterior;
  }
}

function traduz(erro, caminho) {
  if (erro.categoria !== "dado") {
    return (
      `json.decodifica: JSON malformado na linha ${erro.linha}, coluna ${erro.coluna}: ` +
      `${traduz_sintaxe(erro.message, erro.categoria === "fim")}.`
    );
  }
  const r = traduz_dado(erro.message, caminho);
  if (r.caminho === "") return `json.decodifica: ${r.detalhe}.`;
  return `json.decodifica: no campo '${r.caminho}': ${r.detalhe}.`;
}

const SINTAXE = {
  "expected value": "esperava um valor",
  "trailing characters": "sobrou texto depois do JSON",
  "expected `,` or `}`": "esperava ',' ou '}'",
  "expected `,` or `]`": "esperava ',' ou ']'",
  "expected `:`": "esperava ':'",
  "key must be a string": "a chave de um objeto tem de ser texto entre aspas",
  "invalid number": "número inválido",
  "number out of range": "número fora da faixa",
  "trailing comma": "vírgula sobrando",
  "control character (\\u0000-\\u001F) found while parsing a string":
    "caractere de controle dentro de um texto",
  "invalid escape": "escape inválido",
  "expected ident": "esperava true, false ou null",
};

function traduz_sintaxe(m, fim) {
  if (fim) return "o texto acabou antes do fim do JSON";
  return SINTAXE[m] ?? m;
}

// `str::trim` do Rust: o espaço Unicode (White_Space) das pontas.
function apara(s) {
  return s.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, "");
}

function apara_crase(s) {
  return s.replace(/^`+|`+$/g, "");
}

function divide_em(s, sep) {
  const i = s.indexOf(sep);
  return i === -1 ? null : [s.slice(0, i), s.slice(i + sep.length)];
}

function traduz_dado(m, caminho) {
  if (m.startsWith("missing field `")) {
    const campo = m.slice("missing field `".length).replace(/`+$/, "");
    return {
      caminho: caminho === "" ? campo : `${caminho}.${campo}`,
      detalhe: "o campo é obrigatório e não veio",
    };
  }
  if (m.startsWith("duplicate field `")) {
    const campo = m.slice("duplicate field `".length).replace(/`+$/, "");
    return { caminho, detalhe: `o campo '${campo}' veio repetido` };
  }
  for (const prefixo of ["invalid type: ", "invalid value: "]) {
    if (m.startsWith(prefixo)) {
      const partes = divide_em(m.slice(prefixo.length), ", expected ");
      if (partes !== null) {
        return { caminho, detalhe: `esperava ${esperado_pt(partes[1])}, veio ${veio_pt(partes[0])}` };
      }
    }
  }
  if (m.startsWith("unknown variant `")) {
    const partes = divide_em(m.slice("unknown variant `".length), "`");
    if (partes !== null) {
      const [variante, depois] = partes;
      const opcoes = depois.split("`").filter((_, i) => i % 2 === 1);
      return {
        caminho,
        detalhe:
          opcoes.length === 0
            ? `variante desconhecida '${variante}'`
            : `variante desconhecida '${variante}'; esperava uma destas: ${opcoes.join(", ")}`,
      };
    }
  }
  if (m.startsWith("invalid length ")) {
    const partes = divide_em(m.slice("invalid length ".length), ", expected ");
    if (partes !== null) {
      return { caminho, detalhe: `tamanho ${partes[0]} inválido, esperava ${esperado_pt(partes[1])}` };
    }
  }
  return { caminho, detalhe: m };
}

function esperado_pt(e) {
  e = apara(e);
  const fixos = {
    i64: "integer",
    i32: "integer",
    u64: "integer",
    "an integer": "integer",
    f64: "float",
    f32: "float",
    "a float": "float",
    "a boolean": "boolean",
    bool: "boolean",
    "a string": "string",
    "a borrowed string": "string",
    "a sequence": "um array",
    "a map": "um objeto (map)",
    unit: "null (nil)",
  };
  if (Object.hasOwn(fixos, e)) return fixos[e];
  if (e.startsWith("struct ")) return `um objeto ${e.slice("struct ".length)}`;
  for (const p of ["adjacently tagged enum ", "enum "]) {
    if (e.startsWith(p)) return `o enum ${e.slice(p.length)} (objeto com "tipo")`;
  }
  if (e.startsWith("tuple variant ")) {
    return `os dados da variante ${e.slice("tuple variant ".length).replaceAll("::", ".")}`;
  }
  if (e.startsWith("a tuple of size ")) return `${e.slice("a tuple of size ".length)} valores`;
  return e;
}

function veio_pt(v) {
  v = apara(v);
  if (v.startsWith("integer ")) return `o integer ${apara_crase(v.slice(8))}`;
  if (v.startsWith("floating point ")) return `o float ${apara_crase(v.slice(15))}`;
  if (v.startsWith("boolean ")) return `o boolean ${apara_crase(v.slice(8))}`;
  if (v.startsWith("string ")) return `a string ${v.slice(7)}`;
  const fixos = {
    null: "null",
    sequence: "um array",
    map: "um objeto",
    "unit value": "null",
  };
  return Object.hasOwn(fixos, v) ? fixos[v] : v;
}
