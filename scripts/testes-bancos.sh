#!/usr/bin/env bash
# A matriz dos três bancos (T155): a mesma suíte no SQLite, no Postgres 18 e
# no MySQL 8.4.
#
# O Postgres e o MySQL sobem em containers do servidor de homologação, com
# os dados em tmpfs e as portas só no 127.0.0.1 de lá; daqui, um túnel ssh
# as traz. No fim (também numa falha ou num Ctrl+C), o túnel fecha e os
# containers saem. As imagens ficam no servidor: nada de banco no disco
# local.
#
#   scripts/testes-bancos.sh            a suíte inteira
#   scripts/testes-bancos.sh --manter   não derruba os containers no fim
#   scripts/testes-bancos.sh t178       só estes testes da integração
#
# Variáveis:
#   TITAN_SERVIDOR   o servidor (padrão: leonardo@192.168.18.10)
#   TITAN_IMAGEM_PG  a imagem do Postgres 18 (padrão: a pgvector pg18, que já
#                    está no servidor e é o Postgres 18 com a extensão)
#   TITAN_IMAGEM_MY  a imagem do MySQL (padrão: mysql:8.4)
set -euo pipefail

SERVIDOR="${TITAN_SERVIDOR:-leonardo@192.168.18.10}"
IMAGEM_PG="${TITAN_IMAGEM_PG:-pgvector/pgvector:0.8.7-pg18-trixie}"
IMAGEM_MY="${TITAN_IMAGEM_MY:-mysql:8.4}"
PG=titan-matriz-pg
MY=titan-matriz-mysql
# Portas próprias: não colidem com os containers de desenvolvimento
# (55432/53306) nem com um túnel que já esteja aberto para eles.
PORTA_PG=55442
PORTA_MY=53316
MANTER=0
if [[ "${1:-}" == "--manter" ]]; then
    MANTER=1
    shift
fi

RAIZ="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SSH=(ssh -o BatchMode=yes -o ConnectTimeout=5)
TUNEL=""

passo() { printf '\n== %s\n' "$*"; }

limpa() {
    local status=$?
    # Uma vez só: o `exit` daqui dispararia o EXIT de novo.
    trap - EXIT INT TERM
    if [[ -n "$TUNEL" ]]; then
        kill "$TUNEL" 2>/dev/null || true
        wait "$TUNEL" 2>/dev/null || true
    fi
    if [[ $MANTER -eq 0 ]]; then
        "${SSH[@]}" "$SERVIDOR" "docker rm -f $PG $MY >/dev/null 2>&1 || true" || true
        echo "containers removidos."
    else
        echo "containers mantidos: $PG (127.0.0.1:$PORTA_PG) e $MY (127.0.0.1:$PORTA_MY) em $SERVIDOR."
    fi
    exit $status
}

passo "servidor $SERVIDOR"
if ! "${SSH[@]}" "$SERVIDOR" true; then
    echo "o servidor não responde: a matriz precisa do Postgres e do MySQL de lá." >&2
    exit 1
fi
trap limpa EXIT INT TERM

passo "containers"
"${SSH[@]}" "$SERVIDOR" bash -s <<EOF
set -e
docker rm -f $PG $MY >/dev/null 2>&1 || true
docker run -d --name $PG --tmpfs /var/lib/postgresql \
    -e POSTGRES_PASSWORD=titan -e POSTGRES_DB=titan \
    -p 127.0.0.1:$PORTA_PG:5432 $IMAGEM_PG >/dev/null
docker run -d --name $MY --tmpfs /var/lib/mysql \
    -e MYSQL_ROOT_PASSWORD=titan -e MYSQL_DATABASE=titan \
    -p 127.0.0.1:$PORTA_MY:3306 $IMAGEM_MY >/dev/null
EOF

# O MySQL reinicia uma vez durante a inicialização: só vale a consulta que
# passa no banco `titan`.
"${SSH[@]}" "$SERVIDOR" bash -s <<EOF
for i in \$(seq 1 90); do
    if docker exec $PG psql -U postgres -d titan -tAc 'SELECT 1' >/dev/null 2>&1 \
        && docker exec $MY mysql -uroot -ptitan -e 'SELECT 1' titan >/dev/null 2>&1; then
        docker exec $PG psql -U postgres -tAc 'SHOW server_version'
        docker exec $MY mysql -uroot -ptitan -N -e 'SELECT VERSION()' 2>/dev/null
        exit 0
    fi
    sleep 1
done
echo "os bancos não ficaram prontos em 90 s." >&2
docker logs --tail 20 $MY >&2
exit 1
EOF

passo "túnel"
"${SSH[@]}" -N -o ExitOnForwardFailure=yes \
    -L "$PORTA_PG:127.0.0.1:$PORTA_PG" -L "$PORTA_MY:127.0.0.1:$PORTA_MY" "$SERVIDOR" &
TUNEL=$!
for i in $(seq 1 20); do
    if (exec 3<>"/dev/tcp/127.0.0.1/$PORTA_PG") 2>/dev/null && (exec 3<>"/dev/tcp/127.0.0.1/$PORTA_MY") 2>/dev/null; then
        break
    fi
    sleep 0.5
done

export TITAN_TESTE_POSTGRES="postgres://postgres:titan@127.0.0.1:$PORTA_PG/titan"
export TITAN_TESTE_MYSQL="mysql://root:titan@127.0.0.1:$PORTA_MY/titan"
cd "$RAIZ"
# Uma pasta de build para todos os programas gerados: sem ela, cada teste
# compilaria os drivers dos três bancos de novo.
export TITAN_TARGET_DIR="${TITAN_TARGET_DIR:-$RAIZ/target/integracao/1}"
falhas=0
roda() {
    passo "$*"
    if ! "$@"; then
        falhas=$((falhas + 1))
    fi
}

# As consultas, o Active Record, a transação, as migrações (criar →
# aplicar → reverter, conferido pelo catálogo) e a injeção de SQL, nos três
# bancos. Os testes dividem as tabelas: um de cada vez.
# `--nocapture`: cada roteiro diz em que banco conferiu.
if [[ $# -eq 0 ]]; then
    roda cargo test -q -p titan-db --all-features -- --test-threads 1 --nocapture
    set -- t148 t150 t151 t152 t153 t154 t178 t182
fi
# O mesmo programa compilado, nos três: as migrações pelo binário (T153), as
# sementes (T154), a fila de tarefas (T178), o admin (T182) e as regras de `escreve` e
# `privado` (T148–T152), que são do compilador e valem para qualquer banco.
roda cargo test -q -p titanc --test integration -- --test-threads 1 --nocapture "$@"

passo "resultado"
if [[ $falhas -eq 0 ]]; then
    echo "a matriz passou nos três bancos."
else
    echo "$falhas etapa(s) falharam." >&2
    exit 1
fi
