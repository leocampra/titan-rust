// A capability `formata` (Titan Web, T184): números, dinheiro e datas do
// jeito do idioma da página.
//
// A tabela é a do `titan_tempo::idioma`, linha por linha, e não o `Intl`: a
// página do servidor e a do navegador têm de sair iguais, e o `Intl` muda de
// versão para versão. O oráculo compara as duas; o teste daqui, com o `Intl`.

import { abortar, idioma } from "./nucleo.js";
import { dec_de_inteiro, formata as decimal_formata } from "./decimal.js";
import { data_formata } from "./datas.js";
import { formata_local } from "./tempo.js";

const NB = "\u00a0";
const NB_ESTREITO = "\u202f";

const PT_BR = {
  milhar: ".",
  decimal: ",",
  separa_com: 4,
  data: "dd/mm/aaaa",
  doze: false,
  antes: true,
  espaco: true,
  simbolos: {},
};

const REGIOES = {
  "pt-PT": { ...PT_BR, milhar: NB, separa_com: 5, antes: false },
  "en-GB": { ...PT_BR, milhar: ",", decimal: ".", espaco: false },
  "es-MX": {
    ...PT_BR,
    milhar: ",",
    decimal: ".",
    espaco: false,
    simbolos: { MXN: "$", USD: "USD", EUR: "EUR", GBP: "GBP" },
  },
  "es-AR": { ...PT_BR, simbolos: { ARS: "$", EUR: "EUR", GBP: "GBP" } },
};

const LINGUAS = {
  en: {
    ...PT_BR,
    milhar: ",",
    decimal: ".",
    data: "mm/dd/aaaa",
    doze: true,
    espaco: false,
    simbolos: { USD: "$" },
  },
  es: { ...PT_BR, separa_com: 5, antes: false, simbolos: { GBP: "GBP" } },
  fr: { ...PT_BR, milhar: NB_ESTREITO, antes: false, simbolos: { USD: "$US", GBP: "£GB" } },
  de: { ...PT_BR, data: "dd.mm.aaaa", antes: false, simbolos: { USD: "$" } },
  it: { ...PT_BR, separa_com: 5, antes: false, simbolos: { USD: "USD" } },
};

const SIMBOLOS = { BRL: "R$", USD: "US$", EUR: "€", GBP: "£" };
const SEM_CENTAVOS = new Set(["CLP", "JPY", "KRW", "PYG", "VND"]);

const tem = (o, chave) => Object.hasOwn(o, chave);

function jeito() {
  const atual = idioma();
  if (tem(REGIOES, atual)) return REGIOES[atual];
  const lingua = atual.split("-")[0];
  return tem(LINGUAS, lingua) ? LINGUAS[lingua] : PT_BR;
}

function com_jeito(j, x, casas) {
  const texto = decimal_formata(x, casas, j.decimal, "");
  if (/^-?(\d*)/.exec(texto)[1].length < j.separa_com) return texto;
  return decimal_formata(x, casas, j.decimal, j.milhar);
}

/** `formata.numero(x, casas)`: `1.234,50`. */
export function numero(x, casas) {
  return com_jeito(jeito(), x, casas);
}

/** `formata.inteiro(n)`: `1.234`. */
export function inteiro(n) {
  return com_jeito(jeito(), dec_de_inteiro(n), 0);
}

/** `formata.moeda(x, "BRL")`: `R$ 1.234,50`, com as casas da moeda. */
export function moeda(x, moeda) {
  if (!/^[A-Z]{3}$/.test(moeda)) {
    abortar(
      `formata.moeda: '${moeda}' não é o código de uma moeda; use o de três letras ` +
        '("BRL", "USD", "EUR").',
    );
  }
  const j = jeito();
  const texto = com_jeito(j, x, SEM_CENTAVOS.has(moeda) ? 0 : 2);
  const negativo = texto.startsWith("-");
  const valor = negativo ? texto.slice(1) : texto;
  const sinal = negativo ? "-" : "";
  const s = tem(j.simbolos, moeda) ? j.simbolos[moeda] : tem(SIMBOLOS, moeda) ? SIMBOLOS[moeda] : moeda;
  if (!j.antes) return sinal + valor + NB + s;
  // Um código no lugar do símbolo encostaria no número: `CHF1,234.50`.
  return sinal + s + (j.espaco || s === moeda ? NB : "") + valor;
}

/** `formata.data(d)`: `22/12/2026`. */
export function data(d) {
  return data_formata(d, jeito().data);
}

/** `formata.data_hora(t, fuso)`: `22/12/2026 15:04`, no fuso IANA dado. */
export function data_hora(t, fuso) {
  const j = jeito();
  if (!j.doze) return formata_local(t, fuso, `${j.data} hh:mi`);
  const hora = Number(formata_local(t, fuso, "hh"));
  const doze = hora % 12 === 0 ? 12 : hora % 12;
  return `${formata_local(t, fuso, j.data)}, ${doze}:${formata_local(t, fuso, "mi")} ${hora < 12 ? "AM" : "PM"}`;
}
