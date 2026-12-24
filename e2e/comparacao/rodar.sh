#!/usr/bin/env bash
# T196: a mesma API em Titan, Laravel, Django e FastAPI, com o mesmo Postgres
# e a mesma máquina: o servidor de homologação.
#
# Cada programa roda sozinho, preso a um núcleo; o Postgres tem dois, e quem
# gera a carga, o quarto. Assim, quem limita é o programa. São rodadas
# intercaladas, e vale a mediana. O README desta pasta diz o que isto mede, e o
# que não mede.
#
#   e2e/comparacao/rodar.sh                (de dentro de titan-rust/)
#   RODADAS=5 SEGUNDOS=15 e2e/comparacao/rodar.sh
#
# As imagens ficam no servidor (`titan-comparacao-*`); os containers saem.
set -euo pipefail

SERVIDOR=${TITAN_E2E_SERVIDOR:-leonardo@192.168.18.10}
RODADAS=${RODADAS:-3}
SEGUNDOS=${SEGUNDOS:-8}
CONEXOES=${CONEXOES:-32}

aqui=$(cd "$(dirname "$0")" && pwd)
raiz=$(cd "$aqui/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

echo "== construindo o Titan"
cp -r "$aqui/titan" "$tmp/titan"
rm -rf "$tmp/titan/build"
(cd "$raiz" && cargo build --quiet --offline -p titan-cli)
(cd "$tmp/titan" && export TITAN_TARGET_DIR=${TITAN_TARGET_DIR:-$raiz/target/titan-e2e} CARGO_NET_OFFLINE=true \
  && "$raiz/target/debug/titan" construir > /dev/null && "$raiz/target/debug/titan" gerar implantacao > /dev/null \
  && rm -rf build src migracoes)

REMOTO=$(ssh "$SERVIDOR" 'mktemp -d /dados/home/leonardo/titan-comparacao.XXXXXX')
scp -qr "$tmp/titan" "$aqui/django" "$aqui/fastapi" "$aqui/laravel" "$aqui/sementes.sql" "$aqui/mede.py" "$SERVIDOR:$REMOTO/"
ssh "$SERVIDOR" "bash -s -- $(printf '%q ' "$REMOTO" "$RODADAS" "$SEGUNDOS" "$CONEXOES")" <<'REMOTO' | tee "$tmp/saida"
set -euo pipefail
dir=$1; rodadas=$2; segundos=$3; conexoes=$4
cd "$dir"
limpa() {
  docker rm -f titan-comparacao-app titan-comparacao-banco > /dev/null 2>&1 || true
  docker network rm titan-comparacao > /dev/null 2>&1 || true
  rm -rf "$dir"
}
trap limpa EXIT
echo "== as imagens (na primeira vez, uns minutos)"
for app in titan django fastapi laravel; do
  docker build -q -t "titan-comparacao-$app" "$app" > /dev/null
done
docker pull -q ghcr.io/hatoo/oha:latest > /dev/null
docker network create titan-comparacao > /dev/null
docker run -d --name titan-comparacao-banco --network titan-comparacao --cpuset-cpus 1,2 --shm-size 256m \
  --tmpfs /var/lib/postgresql -e POSTGRES_PASSWORD=comparacao -e POSTGRES_DB=comparacao postgres:18-alpine > /dev/null
for _ in $(seq 60); do
  docker exec titan-comparacao-banco psql -h 127.0.0.1 -U postgres comparacao -c 'SELECT 1' > /dev/null 2>&1 && break
  sleep 1
done
docker run --rm --network titan-comparacao -e TITAN_BANCO_URL=postgres://postgres:comparacao@titan-comparacao-banco/comparacao \
  titan-comparacao-titan migracao aplicar
docker exec -i titan-comparacao-banco psql -q -U postgres comparacao < sementes.sql
python3 -I mede.py "$rodadas" "$segundos" "$conexoes"
REMOTO
sed -n '/^{/p' "$tmp/saida" > "$aqui/resultado.json"
