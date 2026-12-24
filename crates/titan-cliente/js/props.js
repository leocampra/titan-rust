// As props de uma tela ou ilha no navegador (T142).
//
// O `json.js` é o porte do `serde_json` com as mesmas mensagens de erro do
// Rust, linha e coluna inclusive: preciso num programa que lê JSON de fora,
// pesado demais (13 KB com gzip) para montar um componente com as props que
// o próprio servidor escreveu. Aqui o JSON já vem lido (`JSON.parse`) e só
// vira os valores do Titan pelos mesmos descritores de tipo: record com o
// `padrao` dos campos, enum com `tipo`/`dados`, map com chave integer. Um
// valor fora da forma é erro, sem a mensagem do serde.

const erro = (esperado, valor, onde) =>
  new Error(`props: esperava ${esperado} em ${onde || "(raiz)"}, veio ${JSON.stringify(valor)}`);

/** O valor do Titan para o JSON já lido `valor`, do tipo descrito em `tipo`. */
export function le_props(tipo, valor, onde = "") {
  const genero = typeof tipo === "string" ? tipo : tipo[0];
  switch (genero) {
    case "nil":
      if (valor !== null) throw erro("null", valor, onde);
      return null;
    case "boolean":
      if (typeof valor !== "boolean") throw erro("boolean", valor, onde);
      return valor;
    case "integer":
      if (!Number.isSafeInteger(valor)) throw erro("integer", valor, onde);
      return valor;
    case "float":
      if (typeof valor !== "number") throw erro("float", valor, onde);
      return valor;
    case "string":
      if (typeof valor !== "string") throw erro("string", valor, onde);
      return valor;
    case "decimal":
    case "data":
    case "data_hora": {
      // T146 e T147: o descritor traz o leitor (`decimal.js`, `datas.js`).
      const lido = typeof valor === "string" ? tipo[1](valor) : { erro: "" };
      if (lido.erro !== undefined) throw erro(tipo[0], valor, onde);
      return lido.valor;
    }
    case "opcional":
      return valor === null ? null : le_props(tipo[1], valor, onde);
    case "relacao":
      // T148: `null` ou ausente é a relação não carregada.
      return valor === null ? undefined : le_props(tipo[1], valor, onde);
    case "array":
      if (!Array.isArray(valor)) throw erro("array", valor, onde);
      return valor.map((x, i) => le_props(tipo[1], x, `${onde}[${i}]`));
    case "map": {
      if (!objeto(valor)) throw erro("map", valor, onde);
      const m = new Map();
      for (const [k, x] of Object.entries(valor)) {
        const chave = tipo[1] === "integer" ? Number(k) : k;
        if (tipo[1] === "integer" && !Number.isSafeInteger(chave)) throw erro("chave integer", k, onde);
        m.set(chave, le_props(tipo[2], x, `${onde}[${JSON.stringify(k)}]`));
      }
      return m;
    }
    case "record": {
      const Classe = tipo[1]();
      if (!objeto(valor)) throw erro(Classe.$json.nome, valor, onde);
      const c = {};
      for (const [nome, prop, t, padrao, privado] of Classe.$json.campos) {
        const aqui = onde ? `${onde}.${nome}` : nome;
        if (Object.hasOwn(valor, nome)) c[prop] = le_props(t, valor[nome], aqui);
        else if (padrao !== null) c[prop] = padrao();
        // T148: o servidor não manda o campo `privado`.
        else if (privado) c[prop] = undefined;
        else if (t[0] === "opcional") c[prop] = null;
        else throw erro(`o campo ${nome}`, valor, onde);
      }
      return new Classe(c);
    }
    case "enum": {
      const Classe = tipo[1]();
      const variante = objeto(valor) && Classe.$json.variantes.find(([n]) => n === valor.tipo);
      if (!variante) throw erro(Classe.$json.nome, valor, onde);
      const [nome, tipos] = variante;
      const aqui = `${onde}.dados`;
      if (tipos.length === 0) return new Classe(nome, []);
      if (tipos.length === 1) return new Classe(nome, [le_props(tipos[0], valor.dados ?? null, aqui)]);
      if (!Array.isArray(valor.dados) || valor.dados.length !== tipos.length) throw erro(`${tipos.length} dados`, valor, onde);
      return new Classe(nome, tipos.map((t, i) => le_props(t, valor.dados[i], `${aqui}[${i}]`)));
    }
    default:
      throw new Error(`props: tipo sem forma JSON (${String(tipo)})`);
  }
}

function objeto(v) {
  return v !== null && typeof v === "object" && !Array.isArray(v);
}
