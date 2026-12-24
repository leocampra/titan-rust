#!/usr/bin/env bash
# A suíte de integração do titanc em fatias (T175).
#
# Quase todo teste gera um programa e o compila em release. Rodando tudo num
# `cargo test` só, cada um recompila o tokio, o axum e o sqlx do zero na
# pasta dele, uma dúzia ao mesmo tempo. Aqui, cada fatia tem uma pasta de
# build que fica (`target/integracao/<n>`, por TITAN_TARGET_DIR) e roda um
# teste por vez: as dependências compilam uma vez por fatia. Uma pasta só
# para todas não serve: dois testes com o mesmo nome de programa trocariam o
# binário um do outro entre o build e a cópia.
#
# O titanc vai em release: em debug, só checar o selfhost leva segundos.
#
#   scripts/testes-integracao.sh              a suíte inteira
#   scripts/testes-integracao.sh t16 t175     só os testes com esses trechos
#
# Variáveis:
#   TITAN_FATIAS   quantas fatias ao mesmo tempo (padrão: 4)
#   TITAN_PULAR    arquivo com nomes de testes a pular, um por linha
set -euo pipefail

RAIZ="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FATIAS="${TITAN_FATIAS:-4}"
NUCLEOS="$(nproc)"
SAIDA="$(mktemp -d)"
trap 'rm -rf "$SAIDA"' EXIT
export CARGO_BUILD_JOBS=$(( NUCLEOS / FATIAS > 0 ? NUCLEOS / FATIAS : 1 ))
# Os programas gerados não têm `Cargo.lock`, e cada build consultaria o índice
# do crates.io: sem rede, o teste não depende dela. Uma dependência nova
# precisa de um `cargo fetch` antes.
export CARGO_NET_OFFLINE=true

cd "$RAIZ"
BIN="$(CARGO_BUILD_JOBS=$NUCLEOS cargo test --offline --release -p titanc --test integration --no-run --message-format=json \
    | python3 -c '
import json, sys
for linha in sys.stdin:
    m = json.loads(linha)
    if m.get("reason") == "compiler-artifact" and m["target"]["name"] == "integration" and m.get("executable"):
        print(m["executable"])')"
[[ -x "$BIN" ]] || { echo "não achei o binário da integração" >&2; exit 1; }

"$BIN" --list --format terse | sed -n 's/: test$//p' > "$SAIDA/todos"
if (( $# )); then
    grep -F "$(printf '%s\n' "$@")" "$SAIDA/todos" > "$SAIDA/escolhidos" || true
else
    cp "$SAIDA/todos" "$SAIDA/escolhidos"
fi
if [[ -n "${TITAN_PULAR:-}" ]]; then
    grep -vxFf "$TITAN_PULAR" "$SAIDA/escolhidos" > "$SAIDA/x" || true
    mv "$SAIDA/x" "$SAIDA/escolhidos"
fi
# Só estes compilam o Polars: ficam todos na fatia 1.
grep 'dados_titan' "$SAIDA/escolhidos" > "$SAIDA/da_1" || true
grep -v 'dados_titan' "$SAIDA/escolhidos" > "$SAIDA/fila" || true

# O próximo da fila comum; as fatias pegam um de cada vez.
proximo() {
    (
        flock 9
        head -n 1 "$SAIDA/fila"
        sed -i 1d "$SAIDA/fila"
    ) 9> "$SAIDA/trava"
}

roda() { # fatia, teste
    local inicio=$SECONDS log="$SAIDA/$2.log" r=ok
    (cd crates/titanc && TITAN_TARGET_DIR="$RAIZ/target/integracao/$1" "$BIN" --exact "$2") > "$log" 2>&1 || r=FALHOU
    grep -q '^test result: ok. 1 passed' "$log" || r=FALHOU
    printf '%s %4ds [%s] %s\n' "$r" $((SECONDS - inicio)) "$1" "$2" | tee -a "$SAIDA/resultado"
    if [[ $r == FALHOU ]]; then cat "$log"; fi
}

fatia() {
    local t
    if [[ $1 == 1 ]]; then
        while read -r t; do roda 1 "$t" < /dev/null; done < "$SAIDA/da_1"
    fi
    while t="$(proximo)" && [[ -n "$t" ]]; do roda "$1" "$t" < /dev/null; done
}

touch "$SAIDA/resultado"
for n in $(seq "$FATIAS"); do fatia "$n" & done
wait

pediram=$(wc -l < "$SAIDA/escolhidos")
passaram=$(grep -c '^ok' "$SAIDA/resultado" || true)
echo "== $passaram de $pediram passaram em ${SECONDS}s"
grep '^FALHOU' "$SAIDA/resultado" || true
[[ "$passaram" == "$pediram" && "$pediram" -gt 0 ]]
