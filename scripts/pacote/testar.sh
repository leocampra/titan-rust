#!/usr/bin/env bash
# O pacote (scripts/pacote.sh) na máquina de quem nunca viu o Titan: um Ubuntu
# sem nada, num contêiner do servidor de homologação. Segue o LEIAME.md e a
# aula de instalação do curso, até a primeira página no ar. Depois compila o
# sistema pronto do curso (o da aula 37, se o curso/conferir.py já rodou) e o põe
# na imagem de produção, que tem a glibc dela: um executável feito num Ubuntu mais
# novo que a imagem não abre.
#
#   scripts/pacote/testar.sh [versão do Ubuntu]   (de dentro de titan-rust/; uns 8
#                                                  minutos; sem a versão, 26.04)
set -euo pipefail

UBUNTU=${1:-26.04}

SERVIDOR=${TITAN_E2E_SERVIDOR:-leonardo@192.168.18.10}
raiz=$(cd "$(dirname "$0")/../.." && pwd)
"$raiz/scripts/pacote.sh"
REMOTO=$(ssh "$SERVIDOR" 'mktemp -d /dados/home/leonardo/titan-pacote.XXXXXX')
scp -q "$raiz/target/pacote/titan.tar.gz" "$SERVIDOR:$REMOTO/"
sistema=$raiz/target/curso/aulas/37/curso/assistencia
if [ -d "$sistema" ]; then
  tar czf - -C "$sistema" --exclude=./assistencia --exclude=./build --exclude=./dados --exclude='*.db*' . | ssh "$SERVIDOR" "cat > $REMOTO/sistema.tar.gz"
fi
ssh "$SERVIDOR" "bash -s -- $REMOTO $UBUNTU" <<'REMOTO'
set -euo pipefail
trap 'rm -rf "$1"' EXIT
cat > "$1/aluno.sh" <<'ALUNO'
set -euo pipefail
hora() { echo "[$(date +%T)] $*"; }
cd ~
tar xzf /tmp/titan.tar.gz
hora "sem o Rust, o instalador diz o que falta"
if titan/instalar.sh; then echo "instalou sem o Rust?" >&2; exit 1; fi
hora "o Rust"
curl -sSf https://sh.rustup.rs | sh -s -- -y -q --profile minimal --default-toolchain none > /tmp/rustup.log 2>&1 || { cat /tmp/rustup.log; exit 1; }
hora "o Titan"
titan/instalar.sh > /tmp/instalar.log 2>&1 || { tail -40 /tmp/instalar.log; exit 1; }
tail -4 /tmp/instalar.log
. ~/.cargo/env
hora "um programa"
printf 'function main(args: {string}): integer\n    print("Oi, mundo!")\n    return 0\nend\n' > oi.titan
titanc oi.titan > /tmp/oi.log 2>&1 || { cat /tmp/oi.log; exit 1; }
[ "$(./oi)" = "Oi, mundo!" ]
hora "um site"
titan novo ola > /dev/null
cd ola
titan servir > /tmp/servir.log 2>&1 &
for _ in $(seq 300); do
  if curl -fs http://127.0.0.1:8000/api/saudacoes/Ana; then echo; no_ar=1; break; fi
  sleep 1
done
[ -n "${no_ar:-}" ] || { cat /tmp/servir.log; exit 1; }
kill %1
hora "no ar"
du -sh ~/titan ~/.cargo ~/.rustup ~/.cache/titan
if [ -f /tmp/sistema.tar.gz ]; then
  mkdir ~/assistencia
  cd ~/assistencia
  tar xzf /tmp/sistema.tar.gz
  hora "o sistema do curso"
  titan construir > /tmp/construir.log 2>&1 || { tail -40 /tmp/construir.log; exit 1; }
  cp assistencia Dockerfile .dockerignore /saida/
  hora "pronto"
fi
ALUNO
mkdir -m 777 "$1/saida"
docker run --rm --name "titan-aluno-$2" --cpus 3 -v "$1:/pacote:ro" -v "$1/saida:/saida" "ubuntu:$2" bash -c '
  set -e
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -qq
  apt-get install -y -qq build-essential curl > /dev/null 2>&1
  useradd -m -s /bin/bash aluno
  install -m644 /pacote/*.tar.gz /pacote/aluno.sh /tmp/
  su - aluno -c "bash /tmp/aluno.sh"
  chmod -R a+rwX /saida'
if [ -f "$1/saida/assistencia" ]; then
  objdump -T "$1/saida/assistencia" 2> /dev/null | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1
  docker build -q -t "titan-aluno:$2" "$1/saida" > /dev/null
  r=0
  docker run --rm "titan-aluno:$2" rotas | tail -2 || r=$?
  docker rmi "titan-aluno:$2" > /dev/null
  exit $r
fi
REMOTO
