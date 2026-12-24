// O arquivo de um formulário no navegador (T175): o espelho do
// `titan_web::arquivo`. Antes de enviar, o `formulario.js` lê o começo do
// arquivo escolhido e diz o tipo pelos bytes, como o servidor: a mensagem
// de "deve ser PNG ou PDF" chega sem subir o arquivo. Quem decide continua
// sendo o servidor.

const BYTES_PARA_O_TIPO = 8 * 1024;

const ASCII = (b, i, n) => String.fromCharCode(...b.subarray(i, i + n));

function e_texto(b) {
  if (b.includes(0)) return false;
  try {
    // Com `stream`, o caractere partido no fim do pedaço não é erro.
    new TextDecoder("utf-8", { fatal: true }).decode(b, { stream: true });
    return true;
  } catch {
    return false;
  }
}

/** O tipo pelos primeiros bytes: a mesma tabela do `tipo_pelos_bytes`. */
export function tipo_pelos_bytes(b) {
  const comeca = (texto) => ASCII(b, 0, texto.length) === texto;
  if (comeca("\x89PNG\r\n\x1a\n")) return "image/png";
  if (comeca("\xFF\xD8\xFF")) return "image/jpeg";
  if (comeca("GIF87a") || comeca("GIF89a")) return "image/gif";
  if (comeca("RIFF") && ASCII(b, 8, 4) === "WEBP") return "image/webp";
  if (comeca("%PDF-")) return "application/pdf";
  if (comeca("PK\x03\x04") || comeca("PK\x05\x06")) return "application/zip";
  if (comeca("\x1F\x8B")) return "application/gzip";
  if (b.length >= 12 && ASCII(b, 4, 4) === "ftyp") {
    const marca = ASCII(b, 8, 4);
    if (marca === "avif" || marca === "avis") return "image/avif";
    if (["heic", "heix", "mif1", "msf1"].includes(marca)) return "image/heic";
    return "video/mp4";
  }
  if (comeca("ID3") || (b.length >= 2 && b[0] === 0xff && (b[1] & 0xe0) === 0xe0)) return "audio/mpeg";
  return e_texto(b) ? "text/plain" : "application/octet-stream";
}

/** O `web.Arquivo` no navegador: o nome, o tipo pelos bytes e o tamanho. */
export class Arquivo {
  constructor(nome, tipo, tamanho) {
    this.nome = nome;
    this.tipo = tipo;
    this.tamanho = tamanho;
  }

  /** De um `File` (ou `Blob`): lê só o começo. */
  static async de(file) {
    const inicio = new Uint8Array(await file.slice(0, BYTES_PARA_O_TIPO).arrayBuffer());
    return new Arquivo(file.name ?? "", tipo_pelos_bytes(inicio), file.size);
  }
}
