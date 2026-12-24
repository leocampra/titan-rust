// `json.codifica` no alvo JS (T123, separado na T142): o texto do
// `serde_json::to_value(x).to_string()` do Rust. Fica fora do `json.js`, o
// porte do leitor do `serde_json`, para o navegador não baixar o leitor
// quando o programa só codifica.
//
// Os tipos chegam descritos pelo código gerado, como no `json.js`.

import { abortar, compara_texto } from "./nucleo.js";

/** `json.codifica(x)`: o `serde_json::to_value(x).to_string()` do Rust. */
export function codifica(tipo, valor) {
  return escreve(tipo, valor);
}

function genero(tipo) {
  return typeof tipo === "string" ? tipo : tipo[0];
}

function escreve(tipo, v) {
  switch (genero(tipo)) {
    case "nil":
      return "null";
    case "boolean":
      return v ? "true" : "false";
    case "integer":
      return String(v);
    case "float":
      return Number.isFinite(v) ? float_json(v) : "null";
    case "decimal":
      // T146: a string canônica, como o `Serialize` do Rust.
      return texto_json(v.toString());
    case "data":
    case "data_hora":
      // T147: o descritor traz o escritor do `datas.js`.
      return texto_json(tipo[2](v));
    case "string":
      return texto_json(v);
    case "opcional":
      return v === null ? "null" : escreve(tipo[1], v);
    case "array":
      return "[" + v.map((x) => escreve(tipo[1], x)).join(",") + "]";
    case "map":
      return objeto([...v].map(([k, x]) => [String(k), escreve(tipo[2], x)]));
    case "record": {
      // T148: o campo `privado` e a relação não carregada ficam de fora.
      const d = tipo[1]().$json;
      const campos = d.campos.filter(([, prop, , , privado]) => !privado && v[prop] !== undefined);
      return objeto(campos.map(([nome, prop, t]) => [nome, escreve(t, v[prop])]));
    }
    case "relacao":
      return escreve(tipo[1], v);
    case "enum": {
      const d = tipo[1]().$json;
      const tipos = d.variantes.find(([n]) => n === v.variante)[1];
      const pares = [["tipo", texto_json(v.variante)]];
      if (tipos.length === 1) pares.push(["dados", escreve(tipos[0], v.campos[0])]);
      else if (tipos.length > 1) {
        pares.push(["dados", "[" + tipos.map((t, i) => escreve(t, v.campos[i])).join(",") + "]"]);
      }
      return objeto(pares);
    }
    default:
      abortar(`json.codifica: tipo sem forma JSON (${String(tipo)}).`);
  }
}

// O `Map` do `serde_json::Value` é um `BTreeMap`: chaves em ordem de bytes
// UTF-8, que é a ordem dos code points.
function objeto(pares) {
  pares.sort((a, b) => compara_texto(a[0], b[0]));
  return "{" + pares.map(([k, x]) => texto_json(k) + ":" + x).join(",") + "}";
}

// O `JSON.stringify` de uma string bem formada escapa exatamente o que o
// `serde_json` escapa (aspas, barra invertida, \b \f \n \r \t e o resto
// abaixo de 0x20 como \u00xx minúsculo).
function texto_json(s) {
  return JSON.stringify(s);
}

/**
 * Um float como o `zmij` o escreve (o `serde_json` 1.0.157 o usa no lugar
 * do `ryu`): os dígitos mais curtos que voltam ao mesmo valor; sem expoente
 * quando o expoente decimal fica em -5..=15, sempre com ponto ou expoente, e
 * o expoente sempre com sinal (`1.0`, `0.00001`, `1e+16`, `1.5e-7`).
 */
export function float_json(x) {
  if (x === 0) return Object.is(x, -0) ? "-0.0" : "0.0";
  const sinal = x < 0 ? "-" : "";
  const [m, e] = Math.abs(x).toExponential().split("e");
  const d = m.replace(".", "");
  const n = d.length;
  const exp = Number(e);
  let s;
  if (exp >= -5 && exp <= 15) {
    if (n - 1 <= exp) s = d + "0".repeat(exp + 1 - n) + ".0";
    else if (exp >= 0) s = d.slice(0, exp + 1) + "." + d.slice(exp + 1);
    else s = "0." + "0".repeat(-exp - 1) + d;
  } else {
    s = (n === 1 ? d : d[0] + "." + d.slice(1)) + "e" + (exp < 0 ? "-" : "+") + Math.abs(exp);
  }
  return sinal + s;
}
