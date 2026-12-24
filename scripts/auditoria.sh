#!/usr/bin/env bash
# As dependências contra as falhas conhecidas (T195): o `Cargo.lock` daqui
# conferido com o banco de avisos do RustSec.
#
# É este `Cargo.lock` que todo programa Titan usa (o titanc o copia para o
# projeto gerado): o que passa aqui vale para eles.
#
#   scripts/auditoria.sh             baixa os avisos novos e confere
#   scripts/auditoria.sh --offline   confere com os avisos já baixados
#
# Sai com erro se houver uma falha de segurança ou de memória (`unsound`). Uma
# versão retirada (`yanked`) ou um projeto sem manutenção só aparece. Para
# corrigir: `cargo update -p <crate>`, a regressão, e isto de novo.
#
# Só o RustSec e o crates.io são consultados, e nada daqui é enviado.
# Rode-o antes de cada versão e uma vez por semana: o aviso novo chega sem
# nada mudar no projeto.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
FERRAMENTAS="$PWD/target/ferramentas"
AUDIT="$(command -v cargo-audit || true)"
if [[ -z "$AUDIT" ]]; then
    AUDIT="$FERRAMENTAS/bin/cargo-audit"
    if [[ ! -x "$AUDIT" ]]; then
        echo "== instalando o cargo-audit em target/ferramentas (uma vez, uns 3 minutos)"
        CARGO_TARGET_DIR="$FERRAMENTAS/alvo" cargo install --quiet --locked --root "$FERRAMENTAS" cargo-audit
        rm -rf "$FERRAMENTAS/alvo"
    fi
fi
REDE=()
if [[ "${1:-}" == "--offline" ]]; then
    REDE=(--no-fetch --stale)
fi
# O `hashbrown` daqui é o do fork do Polars, e o cargo-audit só confere o que vem
# do crates.io. Os programas sem Polars usam a mesma versão, de lá.
LOCK="$(mktemp -d)"
trap 'rm -rf "$LOCK"' EXIT
sed 's|^source = "git+https://github.com/pola-rs/hashbrown.*|source = "registry+https://github.com/rust-lang/crates.io-index"|' \
    Cargo.lock > "$LOCK/Cargo.lock"
"$AUDIT" audit --db "$FERRAMENTAS/advisory-db" --file "$LOCK/Cargo.lock" --deny unsound "${REDE[@]}"
echo "nenhuma falha conhecida nas dependências."
