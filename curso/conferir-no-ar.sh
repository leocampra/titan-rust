#!/usr/bin/env bash
# As aulas 36 e 37 de verdade: o sistema do curso com o Postgres, publicado com
# os arquivos que a aula 37 gera, no Swarm do servidor de homologação. Uma stack
# própria, com banco próprio, que sai inteira no fim. Depois, no Playwright, o que
# depende de JavaScript.
#
#   curso/conferir.py && curso/conferir-no-ar.sh      (de dentro de titan-rust/)
#
# Variáveis: TITAN_E2E_SERVIDOR (leonardo@192.168.18.10) e TITAN_E2E_REDE
# (rede_interna, a do Traefik).
set -euo pipefail

SERVIDOR=${TITAN_E2E_SERVIDOR:-leonardo@192.168.18.10}
REDE=${TITAN_E2E_REDE:-rede_interna}
STACK=curso-assistencia
DOMINIO=$STACK.${SERVIDOR#*@}.nip.io

aqui=$(cd "$(dirname "$0")" && pwd)
projeto=$aqui/../target/curso/aulas/37/curso/assistencia
[ -x "$projeto/assistencia" ] || { echo "rode antes o curso/conferir.py, até a aula 37." >&2; exit 1; }

if ssh "$SERVIDOR" "docker stack ls --format '{{.Name}}' | grep -qx $STACK"; then
  echo "a stack $STACK já está no servidor: veja de quem é antes de tirar." >&2
  exit 1
fi
REMOTO=$(ssh "$SERVIDOR" 'mktemp -d /dados/home/leonardo/titan-curso.XXXXXX')
limpa() {
  ssh "$SERVIDOR" "bash -s -- $REMOTO $STACK" <<'FIM'
docker stack rm "$2" > /dev/null 2>&1
for _ in $(seq 60); do
  [ -z "$(docker ps -aq --filter "label=com.docker.stack.namespace=$2")" ] && break
  sleep 1
done
docker volume rm "$2_dados" "$2_banco" > /dev/null 2>&1
docker rmi "$2:1" > /dev/null 2>&1
rm -rf "$1"
FIM
}
trap limpa EXIT

echo "== enviando e publicando"
scp -q "$projeto"/{assistencia,Dockerfile,.dockerignore,stack.yml} "$aqui/arquivos/traefik.yml" "$SERVIDOR:$REMOTO/"
ssh "$SERVIDOR" "bash -s -- $REMOTO $STACK $DOMINIO $REDE" <<'FIM'
set -euo pipefail
cd "$1"
EMAIL=aluno@exemplo.com docker stack config -c traefik.yml > /dev/null
export IMAGEM=$2:1 DOMINIO=$3 REDE_DO_TRAEFIK=$4 TITAN_SMTP_URL=log: TITAN_EMAIL_DE="Loja <oi@$3>"
export SENHA_DO_BANCO=$(openssl rand -hex 24) TITAN_SEGREDO=$(openssl rand -base64 48)
docker build -q -t "$IMAGEM" . > /dev/null
docker stack deploy --detach=true --resolve-image never -c stack.yml "$2" > /dev/null
for _ in $(seq 90); do
  if [ "$(curl -ks -o /dev/null -w '%{http_code}' --max-time 5 "https://$3/_titan/pronto")" = 200 ]; then
    docker exec "$(docker ps -qf "name=$2_assistencia\." | head -1)" /assistencia semear
    exit 0
  fi
  sleep 1
done
docker service ps --no-trunc "$2_assistencia" | head -6 >&2
docker service logs --tail 20 "$2_assistencia" >&2
exit 1
FIM

echo "== usando"
PYTHONDONTWRITEBYTECODE=1 python3 - "$aqui" "$DOMINIO" <<'FIM'
import pathlib, re, sys
sys.path.insert(0, sys.argv[1])
from conferir import Aluno, confere_resposta
a = Aluno(pathlib.Path(sys.argv[1]), no_ar=sys.argv[2])
def abre(caminho, esperado):
    confere_resposta(a.abre(caminho), esperado, caminho)
def envia(pagina, acao, campos, esperado):
    confere_resposta(a.envia(pagina, acao, campos), esperado, acao)
abre("/", '200 "Troca de tela" "R$ 350,00"')
abre("/ordens", "303 /entrar?volta=%2Fordens")
envia("/entrar", "/entrar", {"email": "bia@loja.exemplo", "senha": "a loja abre as nove"}, "303 /ordens")
abre("/ordens", '200 "4 ordens, R$ 940,00" "Ana Souza" !"Videogame"')
abre("/clientes?busca=ANA", '200 "Ana Souza" !"Caio Lima"')
abre("/ordens/5", "404")
envia("/ordens/novo", "/ordens", {"cliente_id": "1", "aparelho": "Relógio", "defeito": "Não liga", "valor": "149,90"}, "303 /ordens/6")
abre("/ordens/6", '200 "Ordem 6 aberta." "R$ 149,90"')
envia("/ordens/6", "/ordens/6/foto", {"arquivo:foto": "celular.png"}, "303 /ordens/6")
abre("/ordens/6/foto", '200 "PNG"')
envia("/ordens/6", "/ordens/6/avancar", {}, "303 /ordens/6")
envia("/ordens/6", "/ordens/6/avancar", {}, "303 /ordens/6")
abre("/painel", '200 "Pronta" "a receber"')
abre("/api/ordens", '200 "Relógio"')
passe = re.search(r'value="https://[^/]+(/acompanhar/[^"]+)', a.abre("/ordens/6")[2])[1]
a.biscoitos = {}
abre(passe, '200 "Relógio" "Pronta" !"Ana"')
print("tudo certo com o Postgres, em https://" + sys.argv[2])
FIM

echo "== no navegador"
scp -q "$aqui/navegador.mjs" "$SERVIDOR:$REMOTO/"
saida=0
ssh "$SERVIDOR" "bash -s -- $REMOTO $DOMINIO" <<'FIM' || saida=$?
set -euo pipefail
mkdir -p "$1/capturas"
docker run --rm --network host --ipc=host --user "$(id -u):$(id -g)" -e HOME=/tmp \
  -e PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1 -v "$1:/curso" -w /curso mcr.microsoft.com/playwright:v1.64.1-noble \
  sh -c 'npm install --silent --no-audit --no-fund playwright@1.64.1 && node navegador.mjs "$1"' -- "https://$2"
FIM
rm -rf "$aqui/../target/curso/capturas"
scp -qr "$SERVIDOR:$REMOTO/capturas" "$aqui/../target/curso/"
echo "as capturas: target/curso/capturas"
exit $saida
