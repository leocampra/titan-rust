"""T194: pede páginas sem parar enquanto a stack é atualizada, e conta o que falhou.

    python3 carga.py https://endereco arquivo-de-parada

Oito clientes seguram a conexão, quatro abrem uma por pedido e dois enviam o
formulário de avaliação. Falha é uma conexão que cai ou um status que não é o
esperado. O resultado sai em JSON.
"""

import collections
import http.client
import json
import os
import re
import ssl
import sys
import threading
import time
import urllib.parse

base = urllib.parse.urlparse(sys.argv[1])
parada = sys.argv[2]
# O certificado do Traefik de homologação é o dele mesmo.
contexto = ssl._create_unverified_context()
trava = threading.Lock()
contas = collections.Counter()
falhas = []
versoes = collections.Counter()
piores = []


def anota(quem, status, esperado, corpo, levou):
    achada = re.search(r"versão (\d+)", corpo)
    with trava:
        contas[quem] += 1
        piores.append(levou)
        if achada:
            versoes[achada.group(1)] += 1
        if status != esperado and len(falhas) < 20:
            falhas.append(f"{time.time():.1f} {quem}: {status}, e não {esperado}")
        if status != esperado:
            contas["falhas"] += 1


def abre():
    return http.client.HTTPSConnection(base.hostname, base.port or 443, timeout=20, context=contexto)


def pede(conexao, metodo, caminho, corpo=None, cabecalhos=None):
    conexao.request(metodo, caminho, corpo, cabecalhos or {})
    resposta = conexao.getresponse()
    return resposta, resposta.read().decode("utf-8", "replace")


def le(quem, segura):
    conexao = abre()
    while not os.path.exists(parada):
        inicio = time.monotonic()
        try:
            resposta, corpo = pede(conexao, "GET", "/sobre" if contas[quem] % 3 else "/")
            anota(quem, resposta.status, 200, corpo, time.monotonic() - inicio)
            if not segura:
                conexao.close()
        except Exception as e:  # noqa: BLE001
            anota(quem, repr(e), 200, "", time.monotonic() - inicio)
            conexao.close()
            conexao = abre()
        time.sleep(0.02)


def escreve(quem):
    conexao = abre()
    while not os.path.exists(parada):
        inicio = time.monotonic()
        try:
            resposta, pagina = pede(conexao, "GET", "/p/1/avaliar")
            cookie = "; ".join(c.split(";")[0] for c in resposta.headers.get_all("set-cookie") or [])
            token = re.search(r'name="_csrf" value="([^"]+)"', pagina)
            campos = {"_csrf": token.group(1) if token else "", "nome": "Carga", "nota": "5", "comentario": ""}
            tipo = {"content-type": "application/x-www-form-urlencoded", "cookie": cookie}
            resposta, corpo = pede(conexao, "POST", "/p/1/avaliar", urllib.parse.urlencode(campos), tipo)
            anota(quem, resposta.status, 303, corpo, time.monotonic() - inicio)
        except Exception as e:  # noqa: BLE001
            anota(quem, repr(e), 303, "", time.monotonic() - inicio)
            conexao.close()
            conexao = abre()
        time.sleep(0.1)


clientes = [threading.Thread(target=le, args=("segura", True)) for _ in range(8)]
clientes += [threading.Thread(target=le, args=("abre", False)) for _ in range(4)]
clientes += [threading.Thread(target=escreve, args=("escreve",)) for _ in range(2)]
for c in clientes:
    c.start()
for c in clientes:
    c.join()
piores.sort()
print(
    json.dumps(
        {
            "pedidos": sum(contas[q] for q in ("segura", "abre", "escreve")),
            "envios": contas["escreve"],
            "falhas": contas["falhas"],
            "quais": falhas,
            "versoes": dict(sorted(versoes.items())),
            "ms_p99": round(piores[int(len(piores) * 0.99)] * 1000),
        },
        ensure_ascii=False,
    )
)
