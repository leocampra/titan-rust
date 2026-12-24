#!/usr/bin/env bash
# T198: o sistema financeiro (examples/web/financas) no navegador, contra os
# três bancos ao mesmo tempo, no servidor de homologação.
#
# Constrói o programa aqui, leva o binário e os testes ao servidor, sobe um
# Postgres 18 e um MySQL 8.4 só desta rodada (na memória), três cópias do
# programa em 127.0.0.1, e roda o Playwright num container. Nada do Playwright
# nem dos bancos fica no disco local. As capturas voltam para `capturas/`.
#
#   e2e/financas/rodar.sh                    (de dentro de titan-rust/)
#   e2e/financas/rodar.sh --project=mysql    (os argumentos vão ao `playwright test`)
set -euo pipefail

SERVIDOR=${TITAN_E2E_SERVIDOR:-leonardo@192.168.18.10}
IMAGEM=mcr.microsoft.com/playwright:v1.64.1-noble

aqui=$(cd "$(dirname "$0")" && pwd)
raiz=$(cd "$aqui/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

echo "== construindo"
cp -r "$raiz/examples/web/financas" "$tmp/financas"
rm -rf "$tmp/financas/build" "$tmp/financas/financas"
(cd "$raiz" && TITAN_TARGET_DIR=${TITAN_TARGET_DIR:-$raiz/target/titan-e2e} CARGO_NET_OFFLINE=true \
  cargo run --quiet --offline -p titan-cli -- construir "$tmp/financas")

echo "== enviando para $SERVIDOR"
REMOTO=$(ssh "$SERVIDOR" 'mktemp -d /dados/home/leonardo/titan-financas.XXXXXX')
scp -q "$tmp/financas/financas" "$raiz/examples/web/financas/testes/recibo.png" "$raiz/e2e/navegador/package.json" \
  "$raiz/e2e/navegador/apoio.mjs" "$aqui"/*.mjs "$SERVIDOR:$REMOTO/"

echo "== os bancos, o programa e o Playwright"
saida=0
# O ssh junta os argumentos numa linha só: cada um vai citado.
ssh "$SERVIDOR" "bash -s -- $(printf '%q ' "$REMOTO" "$IMAGEM" "$@")" <<'REMOTO' || saida=$?
set -euo pipefail
dir=$1; imagem=$2
shift 2
cd "$dir"
PG=titan-financas-pg MY=titan-financas-mysql
pids=()
limpa() {
  for pid in "${pids[@]}"; do kill "$pid" 2> /dev/null || true; done
  docker rm -f $PG $MY > /dev/null 2>&1 || true
}
trap limpa EXIT
docker rm -f $PG $MY > /dev/null 2>&1 || true
docker run -d --name $PG --tmpfs /var/lib/postgresql -e POSTGRES_PASSWORD=titan -e POSTGRES_DB=titan \
  -p 127.0.0.1:18932:5432 postgres:18-alpine > /dev/null
docker run -d --name $MY --tmpfs /var/lib/mysql -e MYSQL_ROOT_PASSWORD=titan -e MYSQL_DATABASE=titan \
  -p 127.0.0.1:18933:3306 mysql:8.4 > /dev/null
# O MySQL reinicia uma vez ao nascer: só vale a consulta que passa no `titan`,
# pela rede.
for _ in $(seq 90); do
  docker exec $PG psql -h 127.0.0.1 -U postgres -d titan -tAc 'SELECT 1' > /dev/null 2>&1 \
    && docker exec $MY mysql -h127.0.0.1 -uroot -ptitan -e 'SELECT 1' titan > /dev/null 2>&1 && break
  sleep 1
done
sobe() { # nome, porta, banco
  mkdir -p "$1/arquivos"
  export TITAN_BANCO_URL=$3 TITAN_ENDERECO=127.0.0.1:$2 TITAN_URL=http://127.0.0.1:$2
  export TITAN_SEGREDO TITAN_SMTP_URL=log: TITAN_ARQUIVOS="disco:$dir/$1/arquivos" TITAN_MIGRAR=1 TITAN_PROXIES=127.0.0.0/8
  TITAN_SEGREDO=$(openssl rand -base64 48)
  ./financas > "$1.log" 2>&1 &
  pids+=($!)
}
sobe sqlite 18901 "sqlite://$dir/financas.db"
sobe postgres 18902 "postgres://postgres:titan@127.0.0.1:18932/titan"
sobe mysql 18903 "mysql://root:titan@127.0.0.1:18933/titan"
for porta in 18901 18902 18903; do
  for _ in $(seq 100); do
    curl -fsS "http://127.0.0.1:$porta/_titan/pronto" > /dev/null 2>&1 && continue 2
    sleep 0.2
  done
  echo "o programa da porta $porta não subiu:" >&2
  tail -20 ./*.log >&2
  exit 1
done
mkdir -p capturas
r=0
docker run --rm --network host --ipc=host --user "$(id -u):$(id -g)" -e HOME=/tmp \
  -e PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1 -e PORTAS='{"sqlite":18901,"postgres":18902,"mysql":18903}' \
  -v "$dir:/e2e" -w /e2e "$imagem" \
  sh -c 'npm_config_update_notifier=false npm install --no-audit --no-fund --loglevel=error --update-notifier=false && npx playwright test "$@"' -- "$@" || r=$?
# O que o programa registrou de errado também conta.
if grep -h '"nivel":"erro"' ./*.log | head -5 | grep .; then
  echo "o programa registrou erros (acima)" >&2
  r=1
fi
exit $r
REMOTO
rm -rf "$aqui/capturas"
scp -qr "$SERVIDOR:$REMOTO/capturas" "$aqui/capturas" || true
ssh "$SERVIDOR" "rm -rf '$REMOTO'"
exit $saida
