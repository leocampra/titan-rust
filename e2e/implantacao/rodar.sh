#!/usr/bin/env bash
# T194: a loja implantada pelo que o `titan gerar implantacao` escreve, no
# Swarm do servidor de homologação, numa stack própria com Postgres próprio.
#
# Duas versões: a segunda tem uma migração a mais. Com carga o tempo todo,
# confere que nenhuma requisição se perde na atualização nem numa versão
# quebrada (que o Swarm desfaz sozinho), e que o banco fora do ar tira o
# servidor do `/_titan/pronto` sem o matar. No fim, a stack, os volumes e as
# imagens dela saem.
#
#   e2e/implantacao/rodar.sh               (de dentro de titan-rust/)
#   e2e/implantacao/rodar.sh --manter      deixa a stack no ar
#
# Variáveis: TITAN_E2E_SERVIDOR (leonardo@192.168.18.10) e TITAN_E2E_REDE
# (rede_interna, a do Traefik).
set -euo pipefail

SERVIDOR=${TITAN_E2E_SERVIDOR:-leonardo@192.168.18.10}
REDE=${TITAN_E2E_REDE:-rede_interna}
DOMINIO=titan-loja.${SERVIDOR#*@}.nip.io
MANTER=${1:-}

aqui=$(cd "$(dirname "$0")" && pwd)
raiz=$(cd "$aqui/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export TITAN_TARGET_DIR=${TITAN_TARGET_DIR:-$raiz/target/titan-e2e} CARGO_NET_OFFLINE=true
titan() { (cd "$raiz" && cargo build --quiet --offline -p titan-cli) && (cd "$projeto" && "$raiz/target/debug/titan" "$@"); }

echo "== construindo as duas versões da loja"
projeto=$tmp/loja
cp -r "$raiz/examples/web/loja" "$projeto"
rm -rf "$projeto/build" "$projeto/loja"
# Outro nome: os serviços e as rotas do Traefik não podem ser os de outra
# stack do servidor.
sed -i 's/^nome = "loja"/nome = "titan_loja"/' "$projeto/titan.toml"
sed -i 's/^\[web\]$/[web]\nbancos = ["postgres"]/' "$projeto/titan.toml"
sed -i 's/com o catálogo no banco\./com o catálogo no banco, versão 1./' "$projeto/src/moldura.html"
titan gerar implantacao > "$tmp/passos.txt"
titan construir > /dev/null
mkdir "$tmp/v1" "$tmp/v2"
cp "$projeto"/{titan_loja,Dockerfile,.dockerignore,stack.yml} "$tmp/v1/"
printf '\n-- Só para a versão 2 ter uma migração.\nmodelo Novidade\n    texto: string  tamanho 1..80\nend\n' >> "$projeto/src/catalogo.titan"
sed -i 's/versão 1\./versão 2./' "$projeto/src/moldura.html"
titan migracao criar novidade > /dev/null
titan construir > /dev/null
cp "$projeto"/{titan_loja,Dockerfile,.dockerignore} "$tmp/v2/"
cp "$aqui/carga.py" "$tmp/"

echo "== enviando para $SERVIDOR"
REMOTO=$(ssh "$SERVIDOR" 'mktemp -d /dados/home/leonardo/titan-implantacao.XXXXXX')
scp -qr "$tmp/v1" "$tmp/v2" "$tmp/carga.py" "$SERVIDOR:$REMOTO/"

ssh "$SERVIDOR" "bash -s -- $(printf '%q ' "$REMOTO" "$REDE" "$DOMINIO" "$MANTER")" <<'REMOTO'
set -euo pipefail
dir=$1; rede=$2; dominio=$3; manter=${4:-}
stack=titan-loja
servico=${stack}_titan-loja
cd "$dir"
if docker stack ls --format '{{.Name}}' | grep -qx "$stack"; then
  echo "a stack $stack já está no ar (uma rodada com --manter?): tire-a com \`docker stack rm $stack\`." >&2
  rm -rf "$dir"
  exit 1
fi
limpa() {
  local status=$?
  trap - EXIT
  touch parada
  if [ "$manter" = --manter ]; then
    echo "a stack ficou no ar: https://$dominio (docker stack rm $stack; volumes ${stack}_dados e ${stack}_banco)"
  else
    docker stack rm "$stack" > /dev/null 2>&1 || true
    for _ in $(seq 60); do
      [ -z "$(docker ps -aq --filter "label=com.docker.stack.namespace=$stack")" ] && break
      sleep 1
    done
    docker volume rm "${stack}_dados" "${stack}_banco" > /dev/null 2>&1 || true
    docker rmi titan_loja:1 titan_loja:2 titan_loja:3 > /dev/null 2>&1 || true
  fi
  rm -rf "$dir"
  exit $status
}
trap limpa EXIT
falha() { echo "FALHOU: $*" >&2; docker service ps --no-trunc "$servico" | head -8 >&2; docker service logs --tail 15 "$servico" >&2 || true; exit 1; }
status() { curl -ks -o /dev/null -w '%{http_code}' --max-time 5 "https://$dominio$1" || true; }
espera() { # espera <segundos> <o quê> <comando...>
  local ate=$((SECONDS + $1)) o_que=$2
  shift 2
  until "$@"; do [ $SECONDS -lt $ate ] || falha "$o_que não aconteceu a tempo"; sleep 0.5; done
}
responde() { [ "$(status "$1")" = "$2" ]; }

echo "== as imagens"
docker build -q -t titan_loja:1 v1 > /dev/null
docker build -q -t titan_loja:2 v2 > /dev/null
printf 'FROM titan_loja:2\nENTRYPOINT ["/titan_loja", "quebrada"]\n' | docker build -q -t titan_loja:3 - > /dev/null
docker images --format '{{.Repository}}:{{.Tag}} {{.Size}}' titan_loja

echo "== sem uma variável, o deploy para e diz qual falta"
if saida=$(IMAGEM=titan_loja:1 docker stack config -c v1/stack.yml 2>&1); then falha "aceitou sem as variáveis"; fi
echo "$saida" | tail -1

echo "== a primeira versão"
export DOMINIO=$dominio REDE_DO_TRAEFIK=$rede SENHA_DO_BANCO TITAN_SEGREDO TITAN_SMTP_URL=log: TITAN_EMAIL_DE='Loja <loja@exemplo.com>'
SENHA_DO_BANCO=$(openssl rand -hex 24); TITAN_SEGREDO=$(openssl rand -base64 48)
implanta() { IMAGEM=titan_loja:$1 docker stack deploy --detach=true --resolve-image never -c v1/stack.yml "$stack" > /dev/null; }
implanta 1
espera 180 "a loja no ar" responde / 200
container() { docker ps -qf "name=$servico\\." | head -1; }
docker exec "$(container)" /titan_loja semear
# O filtro do Docker é por prefixo, e o do banco começa igual.
replicas() { [ "$(docker service ls --format '{{.Name}} {{.Replicas}}' | awk -v s="$servico" '$1 == s {print $2}')" = "$1" ]; }
espera 30 "as duas réplicas" replicas 2/2
docker inspect "$(container)" --format 'usuário {{.Config.User}}, só leitura {{.HostConfig.ReadonlyRootfs}}, saúde {{.State.Health.Status}}'
[ "$(status /docs)" = 404 ] || falha "o /docs está no ar"
curl -ksI "https://$dominio/entrar" | grep -qi 'set-cookie: __Host-' || falha "o cookie não é o do HTTPS"

echo "== a atualização, com carga"
estado() { docker service inspect "$servico" --format '{{if .UpdateStatus}}{{.UpdateStatus.State}}{{end}}'; }
esta() { [ "$(estado)" = "$1" ]; }
python3 -I carga.py "https://$dominio" "$dir/parada" > carga.json 2> carga.err &
carga=$!
sleep 4
implanta 2
espera 180 "a atualização" esta completed
sleep 4

echo "== uma versão quebrada, com carga"
implanta 3
espera 240 "a volta à anterior" esta rollback_completed
sleep 2
touch parada; wait "$carga" || falha "a carga: $(cat carga.err)"
cat carga.json
python3 -I - carga.json <<'PY' || falha "a carga"
import json, sys
c = json.load(open(sys.argv[1]))
assert c["falhas"] == 0, c["quais"]
assert set(c["versoes"]) == {"1", "2"}, c["versoes"]
assert c["pedidos"] > 1000 and c["envios"] > 50, c
PY
[ "$(docker service inspect "$servico" --format '{{.Spec.TaskTemplate.ContainerSpec.Image}}')" = titan_loja:2 ] || falha "não voltou à versão 2"
docker exec "$(container)" /titan_loja migracao estado

echo "== o banco fora do ar"
antes=$(docker ps -qf "name=$servico\\." | sort)
[ "$(status /_titan/pronto)" = 200 ] || falha "não está pronto"
docker service scale --detach=true "${stack}_titan-loja-banco=0" > /dev/null
espera 60 "o pronto cair" responde /_titan/pronto 503
[ "$(status /_titan/saude)" = 200 ] || falha "a saúde caiu com o banco"
sleep 20
[ "$antes" = "$(docker ps -qf "name=$servico\\." | sort)" ] || falha "o Swarm trocou as réplicas"
docker service scale --detach=true "${stack}_titan-loja-banco=1" > /dev/null
espera 90 "o banco voltar" responde /_titan/pronto 200
espera 10 "a página voltar" responde / 200
echo "== tudo certo"
REMOTO
