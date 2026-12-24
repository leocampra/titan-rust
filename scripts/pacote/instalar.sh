#!/usr/bin/env bash
# Instala o Titan: compila o `titan` (a CLI), o `titanc` (o compilador) e o
# `titan-lsp` (o do editor) e os põe em ~/.cargo/bin, onde o Rust já fica.
#
#   ./instalar.sh
#
# Deixe esta pasta onde está: os programas que você compilar usam os fontes
# dela. Se a mudar de lugar, rode o `./instalar.sh` de novo.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

falta() { echo "falta $1. $2" >&2; exit 1; }
command -v cc > /dev/null || falta "um compilador C" "No Ubuntu: sudo apt install build-essential"
if ! command -v cargo > /dev/null; then
  [ -x "$HOME/.cargo/bin/cargo" ] || falta "o Rust" "Instale pelo https://rustup.rs e abra outro terminal."
  export PATH="$HOME/.cargo/bin:$PATH"
fi

echo "== compilando o Titan (só desta vez; alguns minutos)"
cargo build --release --locked -p titan-cli -p titanc -p titan-lsp

destino="${CARGO_HOME:-$HOME/.cargo}/bin"
mkdir -p "$destino"
for programa in titan titanc titan-lsp; do
  # Um que esteja rodando não deixa escrever por cima: troca a entrada.
  cp "target/release/$programa" "$destino/.$programa.novo"
  mv -f "$destino/.$programa.novo" "$destino/$programa"
done
echo
echo "Instalado em $destino: titan, titanc e titan-lsp."
echo "Para o VS Code: code --install-extension \"$PWD/titan-vscode.vsix\""
case ":$PATH:" in
  *":$destino:"*) ;;
  *) echo "Abra outro terminal antes de usar (o $destino ainda não está no PATH)." ;;
esac
