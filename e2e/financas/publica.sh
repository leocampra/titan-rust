#!/usr/bin/env bash
# T198: põe o sistema financeiro (examples/web/financas) no ar no servidor de
# homologação, ou o atualiza. Usa os arquivos do `titan gerar implantacao`, que
# são os do exemplo.
#
#   e2e/financas/publica.sh        (de dentro de titan-rust/)
#
# Na primeira vez, sorteia os segredos e os guarda no servidor, em
# ~/stacks/financas.env (só o dono lê). As seguintes usam os mesmos. O e-mail
# vai para a caixa de testes da homologação, e não sai dela.
set -euo pipefail

SERVIDOR=${TITAN_E2E_SERVIDOR:-leonardo@192.168.18.10}
DOMINIO=${DOMINIO:-financas.192.168.18.10.nip.io}
REDE=${REDE_DO_TRAEFIK:-rede_interna}
SMTP=${TITAN_SMTP_URL:-smtp://mailpit:1025?tls=nao}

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
REMOTO=$(ssh "$SERVIDOR" 'mktemp -d /dados/home/leonardo/titan-publica.XXXXXX')
scp -q "$tmp/financas"/{financas,Dockerfile,.dockerignore,stack.yml} "$SERVIDOR:$REMOTO/"

ssh "$SERVIDOR" "bash -s -- $(printf '%q ' "$REMOTO" "$DOMINIO" "$REDE" "$SMTP" "$(date +%Y%m%d-%H%M%S)")" <<'REMOTO'
set -euo pipefail
dir=$1 dominio=$2 rede=$3 smtp=$4 versao=$5
trap 'rm -rf "$dir"' EXIT
cd "$dir"
segredos=$HOME/stacks/financas.env
if [ ! -e "$segredos" ]; then
  # Um banco sem os segredos dele não abre: melhor parar do que sortear outros.
  if docker volume inspect financas_banco > /dev/null 2>&1; then
    echo "o volume financas_banco existe, mas $segredos não: devolva os segredos antes." >&2
    exit 1
  fi
  (umask 077; printf 'SENHA_DO_BANCO=%s\nTITAN_SEGREDO=%s\n' "$(openssl rand -hex 24)" "$(openssl rand -base64 48)" > "$segredos")
  echo "segredos novos em $segredos"
fi
set -a
. "$segredos"
IMAGEM=financas:$versao DOMINIO=$dominio REDE_DO_TRAEFIK=$rede TITAN_SMTP_URL=$smtp TITAN_EMAIL_DE="Finanças <financas@$dominio>"
set +a

echo "== a imagem $IMAGEM"
docker build -q -t "$IMAGEM" . > /dev/null
echo "== a stack financas"
docker stack deploy --detach=true --resolve-image never -c stack.yml financas

imagem_no_ar() { docker service inspect financas_financas --format '{{.Spec.TaskTemplate.ContainerSpec.Image}}'; }
estado() { docker service inspect financas_financas --format '{{if .UpdateStatus}}{{.UpdateStatus.State}}{{end}}'; }
replicas() { docker service ls --format '{{.Name}} {{.Replicas}}' | awk '$1 == "financas_financas" {print $2}'; }
for _ in $(seq 120); do
  case "$(estado)" in
    rollback* | paused) break ;;
    '' | completed)
      if [ "$(replicas)" = 2/2 ] && [ "$(imagem_no_ar)" = "$IMAGEM" ] \
        && [ "$(curl -ks -o /dev/null -w '%{http_code}' --max-time 5 "https://$dominio/_titan/pronto")" = 200 ]; then
        echo "no ar: https://$dominio ($IMAGEM)"
        exit 0
      fi ;;
  esac
  sleep 2
done
echo "não ficou de pé (estado: $(estado), réplicas: $(replicas))" >&2
docker service ps --no-trunc financas_financas | head -6 >&2
docker service logs --tail 20 financas_financas >&2 || true
exit 1
REMOTO
