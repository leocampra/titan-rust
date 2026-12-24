"""T196: mede cada programa da comparação. Roda no servidor, pelo `rodar.sh`.

    python3 mede.py rodadas segundos conexoes

As linhas de progresso saem no stderr; o resultado, uma linha de JSON no stdout.
"""

import glob
import http.client
import json
import re
import statistics
import subprocess
import sys
import time

rodadas, segundos, conexoes = (int(a) for a in sys.argv[1:4])
APP, BANCO, REDE = "titan-comparacao-app", "titan-comparacao-banco", "titan-comparacao"
SEGREDO = "0123456789abcdef0123456789abcdef0123456789abcdef"
URL_DO_BANCO = f"postgres://postgres:comparacao@{BANCO}/comparacao"
LARAVEL = {
    "APP_ENV": "production",
    "APP_DEBUG": "false",
    "APP_KEY": "base64:MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=",
    "LOG_CHANNEL": "stderr",
    "DB_CONNECTION": "pgsql",
    "DB_HOST": BANCO,
    "DB_DATABASE": "comparacao",
    "DB_USERNAME": "postgres",
    "DB_PASSWORD": "comparacao",
    # O padrão grava uma linha no banco por visita sem cookie.
    "SESSION_DRIVER": "cookie",
    "CACHE_STORE": "file",
}
PROGRAMAS = {
    "titan": ("titan", {"TITAN_BANCO_URL": URL_DO_BANCO, "TITAN_SEGREDO": SEGREDO}),
    "fastapi": ("fastapi", {"BANCO": BANCO}),
    "django": ("django", {"BANCO": BANCO, "SEGREDO": SEGREDO}),
    "laravel (octane)": ("laravel", {**LARAVEL, "MODO": "octane"}),
    "laravel (php-server)": ("laravel", {**LARAVEL, "MODO": "php-server"}),
}
PEDIDO = {"cliente": "Ana", "produto_id": 7, "quantidade": 3}
CENARIOS = {
    "ler": ["/api/produtos?c=casa"],
    "gravar": ["/api/pedidos", "-m", "POST", "-T", "application/json", "-d", json.dumps(PEDIDO)],
    "página": ["/produtos?c=casa"],
}


def roda(*args):
    feito = subprocess.run(args, capture_output=True, text=True)
    if feito.returncode != 0:
        raise SystemExit(f"{' '.join(args)}: {feito.stderr[-2000:]}")
    return feito.stdout.strip()


def ocupacao(durante=1.0):
    """Quanto da máquina está em uso, de 0 a 1."""

    def le():
        n = [int(x) for x in open("/proc/stat").readline().split()[1:9]]
        return sum(n), n[3] + n[4]

    antes = le()
    time.sleep(durante)
    depois = le()
    return 1 - (depois[1] - antes[1]) / (depois[0] - antes[0])


def espera_calma():
    """A máquina tem outros serviços: espera um pouco eles sossegarem. Se não
    sossegam, `por_cpu` ainda vale: conta só o tempo de CPU do programa."""
    ate = time.time() + 6
    while (o := ocupacao()) > 0.12 and time.time() < ate:
        time.sleep(1)
    return o


def cpu(container):
    ident = roda("docker", "inspect", "-f", "{{.Id}}", container)
    (caminho,) = glob.glob(f"/sys/fs/cgroup/**/docker-{ident}.scope/cpu.stat", recursive=True)
    return int(re.search(r"usage_usec (\d+)", open(caminho).read()).group(1)) / 1e6


def pede(ip, metodo, caminho, corpo=None):
    c = http.client.HTTPConnection(ip, 8000, timeout=5)
    c.request(metodo, caminho, corpo and json.dumps(corpo), {"content-type": "application/json"} if corpo else {})
    r = c.getresponse()
    return r.status, r.read().decode()


def confere(ip):
    """As quatro respondem o mesmo: os dados, o total e as linhas da página."""
    status, corpo = pede(ip, "GET", CENARIOS["ler"][0])
    lista = json.loads(corpo)
    itens = [(i["id"], i["nome"], float(i["preco"]), i["estoque"]) for i in lista["itens"]]
    assert (status, len(itens), lista["total"]) == (200, 20, 200), corpo[:300]
    status, corpo = pede(ip, "POST", "/api/pedidos", PEDIDO)
    assert status == 200 and float(json.loads(corpo)["total"]) == 3.21, (status, corpo[:300])
    status, _ = pede(ip, "POST", "/api/pedidos", {**PEDIDO, "quantidade": 101})
    assert status in (422, 302), status
    status, _ = pede(ip, "POST", "/api/pedidos", {**PEDIDO, "produto_id": 999999})
    assert status == 404, status
    status, pagina = pede(ip, "GET", "/produtos?c=casa")
    assert status == 200 and pagina.count("<tr>") == 50 and "Produto &lt;" in pagina and "Produto <" not in pagina, pagina[:600]
    return itens


def carga(ip, args, durante):
    caminho, *resto = args
    saida = roda(
        "docker", "run", "--rm", "--network", REDE, "--cpuset-cpus", "3", "ghcr.io/hatoo/oha:latest",
        "--no-tui", "--output-format", "json", "-z", f"{durante}s", "-c", str(conexoes), *resto, f"http://{ip}:8000{caminho}",
    )  # fmt: skip
    r = json.loads(saida)
    status = r["statusCodeDistribution"]
    # O que estava no meio quando o tempo acabou não é erro.
    erros = {k: v for k, v in r["errorDistribution"].items() if "deadline" not in k}
    if set(status) != {"200"} or erros:
        raise SystemExit(f"respostas erradas em {caminho}: {status} {erros}")
    return r["summary"]["requestsPerSec"], r["latencyPercentiles"]["p50"] * 1000, r["latencyPercentiles"]["p99"] * 1000


medidas = {p: {c: [] for c in CENARIOS} for p in PROGRAMAS}
memoria = {p: [] for p in PROGRAMAS}
vizinhos = []
iguais = None
for rodada in range(rodadas):
    for programa, (imagem, ambiente) in PROGRAMAS.items():
        subprocess.run(["docker", "rm", "-f", APP], capture_output=True)
        roda("docker", "exec", BANCO, "psql", "-q", "-U", "postgres", "comparacao", "-c", "TRUNCATE pedido; CHECKPOINT")
        variaveis = [x for k, v in {**ambiente, "NUCLEOS": "1"}.items() for x in ("-e", f"{k}={v}")]
        roda("docker", "run", "-d", "--name", APP, "--network", REDE, "--cpuset-cpus", "0", "--memory", "1g",
             "--log-driver", "none", *variaveis, f"titan-comparacao-{imagem}")  # fmt: skip
        ip = roda("docker", "inspect", "-f", "{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}", APP)
        ate = time.time() + 60
        while True:
            try:
                pede(ip, "GET", CENARIOS["ler"][0])
                break
            except OSError:
                if time.time() > ate:
                    raise SystemExit(f"{programa} não subiu")
                time.sleep(0.2)
        itens = confere(ip)
        iguais = iguais or itens
        assert itens == iguais, f"{programa} respondeu outros dados"
        for cenario, args in CENARIOS.items():
            carga(ip, args, 3)
            vizinhos.append(espera_calma())
            antes, inicio = (cpu(APP), cpu(BANCO)), time.time()
            por_segundo, p50, p99 = carga(ip, args, segundos)
            # A subida do container da carga também conta no tempo.
            depois, levou = (cpu(APP), cpu(BANCO)), time.time() - inicio
            medidas[programa][cenario].append(
                (por_segundo, p50, p99, (depois[0] - antes[0]) / levou, (depois[1] - antes[1]) / levou,
                 por_segundo * segundos / (depois[0] - antes[0]))
            )
            print(f"{rodada + 1} {programa} {cenario}: {por_segundo:.0f}/s p99 {p99:.1f} ms", file=sys.stderr, flush=True)
        uso = roda("docker", "stats", "--no-stream", "--format", "{{.MemUsage}}", APP).split(" / ")[0]
        numero, unidade = re.fullmatch(r"([\d.]+)(\w+)", uso).groups()
        memoria[programa].append(float(numero) * {"KiB": 1 / 1024, "MiB": 1, "GiB": 1024}[unidade])

versoes = {
    "python": roda("docker", "run", "--rm", "titan-comparacao-django", "pip", "freeze").splitlines()
    + roda("docker", "run", "--rm", "titan-comparacao-fastapi", "pip", "freeze").splitlines(),
    "php": roda("docker", "run", "--rm", "titan-comparacao-laravel", "sh", "-c",
                "php -r 'echo PHP_VERSION;'; echo; composer show laravel/framework | grep versions; composer show laravel/octane | grep versions; frankenphp version").splitlines(),
}  # fmt: skip
versoes["python"] = sorted({v for v in versoes["python"] if re.match(r"(?i)(django|gunicorn|fastapi|sqlmodel|uvicorn|psycopg)==", v)})
resultado = {"rodadas": rodadas, "segundos": segundos, "conexoes": conexoes, "versoes": versoes}
resultado["vizinhos_max"] = round(max(vizinhos), 2)
resultado["programas"] = {
    p: {
        "memoria_mb": round(statistics.median(memoria[p])),
        **{
            c: {
                "por_segundo": round(statistics.median(m[0] for m in v)),
                "faixa": [round(min(m[0] for m in v)), round(max(m[0] for m in v))],
                "por_cpu": round(statistics.median(m[5] for m in v)),
                "faixa_por_cpu": [round(min(m[5] for m in v)), round(max(m[5] for m in v))],
                "p50_ms": round(statistics.median(m[1] for m in v), 1),
                "p99_ms": round(statistics.median(m[2] for m in v), 1),
                "nucleos_do_programa": round(statistics.median(m[3] for m in v), 2),
                "nucleos_do_banco": round(statistics.median(m[4] for m in v), 2),
            }
            for c, v in cenarios.items()
        },
    }
    for p, cenarios in medidas.items()
}
print(json.dumps(resultado, ensure_ascii=False))
