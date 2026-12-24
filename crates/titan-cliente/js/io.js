// Capability `io` no alvo JS (T123): só no Node, para os testes e o oráculo
// Rust × JS — no navegador não há sistema de arquivos, e o compilador recusa
// `import io` num módulo do cliente. As mensagens são as do `titan-io`,
// inclusive o texto do erro do sistema operacional no formato do Rust
// (`No such file or directory (os error 2)`).

import { readFileSync, writeFileSync } from "node:fs";

import { abortar } from "./nucleo.js";

// O `strerror` do Linux para os erros que um programa encontra de fato.
const DESCRICOES = {
  ENOENT: [2, "No such file or directory"],
  EACCES: [13, "Permission denied"],
  EEXIST: [17, "File exists"],
  ENOTDIR: [20, "Not a directory"],
  EISDIR: [21, "Is a directory"],
  EMFILE: [24, "Too many open files"],
  ENOSPC: [28, "No space left on device"],
  EROFS: [30, "Read-only file system"],
  ENAMETOOLONG: [36, "File name too long"],
};

function comoNoRust(erro) {
  const d = DESCRICOES[erro.code];
  return d ? `${d[1]} (os error ${d[0]})` : erro.message;
}

const decodificador = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

/** `io.ler_arquivo(caminho)`: o arquivo inteiro, que tem de ser UTF-8. */
export function ler_arquivo(caminho) {
  let dados;
  try {
    dados = readFileSync(caminho);
  } catch (erro) {
    abortar(`não foi possível ler o arquivo '${caminho}': ${comoNoRust(erro)}`);
  }
  try {
    return decodificador.decode(dados);
  } catch {
    abortar(
      `não foi possível ler o arquivo '${caminho}': stream did not contain valid UTF-8`,
    );
  }
}

/** `io.escrever_arquivo(caminho, conteudo)`. */
export function escrever_arquivo(caminho, conteudo) {
  try {
    writeFileSync(caminho, conteudo);
  } catch (erro) {
    abortar(`não foi possível escrever o arquivo '${caminho}': ${comoNoRust(erro)}`);
  }
}
