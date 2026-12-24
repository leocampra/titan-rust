#!/usr/bin/env bash
# T144: os testes no navegador do Titan Web, no servidor de homologação.
#
# Constrói a loja de exemplo aqui, leva o binário e os testes ao servidor,
# sobe a loja lá (em 127.0.0.1) e roda o Playwright num container com a rede
# do host. Nada do Playwright (pacote nem navegador) fica no disco local.
#
#   e2e/navegador/rodar.sh                 (de dentro de titan-rust/)
#   e2e/navegador/rodar.sh -g "ilha"       (os argumentos vão ao `playwright test`)
#
# Variáveis: TITAN_E2E_SERVIDOR (leonardo@192.168.18.10), TITAN_E2E_DIR
# (/dados/home/leonardo/titan-e2e) e TITAN_E2E_PORTA (18890).
set -euo pipefail

SERVIDOR=${TITAN_E2E_SERVIDOR:-leonardo@192.168.18.10}
REMOTO=${TITAN_E2E_DIR:-/dados/home/leonardo/titan-e2e}
PORTA=${TITAN_E2E_PORTA:-18890}
IMAGEM=mcr.microsoft.com/playwright:v1.64.1-noble

aqui=$(cd "$(dirname "$0")" && pwd)
raiz=$(cd "$aqui/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

echo "== construindo a loja"
cp -r "$raiz/examples/web/loja" "$tmp/loja"
rm -rf "$tmp/loja/build" "$tmp/loja/loja"
# O `target/` do projeto gerado fica entre as rodadas: só a loja recompila.
(cd "$raiz" && TITAN_TARGET_DIR=${TITAN_TARGET_DIR:-$raiz/target/titan-e2e} \
  cargo run --quiet -p titan-cli -- construir "$tmp/loja")

echo "== enviando para $SERVIDOR:$REMOTO"
ssh "$SERVIDOR" "mkdir -p '$REMOTO'"
scp -q "$tmp/loja/loja" "$aqui/package.json" "$aqui/playwright.config.mjs" "$aqui/apoio.mjs" "$aqui"/*.spec.mjs "$SERVIDOR:$REMOTO/"

echo "== rodando o Playwright"
# O ssh junta os argumentos numa linha só: cada um vai citado.
ssh "$SERVIDOR" "bash -s -- $(printf '%q ' "$REMOTO" "$PORTA" "$IMAGEM" "$@")" <<'REMOTO'
set -euo pipefail
dir=$1; porta=$2; imagem=$3
shift 3
cd "$dir"
# A loja de uma rodada anterior que tenha ficado de pé (só a nossa, pelo pid).
if [ -f loja.pid ] && kill -0 "$(cat loja.pid)" 2>/dev/null; then kill "$(cat loja.pid)"; fi
# T156: o catálogo é um SQLite novo a cada rodada, com a migração e as
# sementes.
export TITAN_BANCO_URL="sqlite://$dir/loja.db"
rm -f loja.db loja.db-*
# T186: as contas (o segredo é desta rodada), os e-mails no log da loja, que
# os testes leem, e as fotos numa pasta nova.
export TITAN_SEGREDO=$(openssl rand -base64 48)
export TITAN_SMTP_URL=log: TITAN_URL="http://127.0.0.1:$porta"
export TITAN_ARQUIVOS="disco:$dir/arquivos"
rm -rf arquivos
./loja migracao aplicar
./loja semear
TITAN_ENDERECO=127.0.0.1:$porta nohup ./loja > loja.log 2>&1 &
echo $! > loja.pid
trap 'kill "$(cat loja.pid)" 2>/dev/null || true; rm -f loja.pid' EXIT
for _ in $(seq 50); do
  curl -fsS "http://127.0.0.1:$porta/_titan/saude" > /dev/null 2>&1 && break
  sleep 0.2
done
docker run --rm --network host --ipc=host --user "$(id -u):$(id -g)" -e HOME=/tmp \
  -e PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1 -e TITAN_URL="http://127.0.0.1:$porta" \
  -v "$dir:/e2e" -w /e2e "$imagem" \
  sh -c 'npm install --no-audit --no-fund --loglevel=error --update-notifier=false && npx playwright test "$@"' -- "$@"
REMOTO
