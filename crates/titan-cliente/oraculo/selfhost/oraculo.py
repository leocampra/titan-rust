#!/usr/bin/env python3
"""Oráculo do selfhost Rust × Node (T124).

Compila o `selfhost/` (o compilador do Titan escrito em Titan) com `titanc
--alvo ambos --node`, gera programas mutados a partir dos `examples/` e do
`selfhost/ast.titan` (linhas apagadas ou repetidas, trechos trocados por
pedaços de sintaxe) e roda o `titanself` nos dois alvos em três modos
(`--tokens`, `--arvore` e o pipeline inteiro). Confere stdout, stderr e código
de saída. Os mutantes passam pelos caminhos de erro do lexer, do parser e do
checker auto-hospedados, que os testes de integração não alcançam.

    cargo build -p titanc
    python3 crates/titan-cliente/oraculo/selfhost/oraculo.py [--semente N] [--por-fonte N]

Termina com código 1 se houver diferença. Foi este oráculo que achou a saída
cortada do `node` em pipe (o `process.exit` do `executar`, T124).
"""

import argparse, os, random, shutil, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

AQUI = os.path.dirname(os.path.abspath(__file__))
RAIZ = os.path.abspath(os.path.join(AQUI, "..", "..", "..", ".."))

p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
p.add_argument("--titanc", default=os.path.join(RAIZ, "target", "debug", "titanc"))
p.add_argument("--semente", type=int, default=1)
p.add_argument("--por-fonte", type=int, default=60, help="mutantes por arquivo-fonte")
p.add_argument("--mostra", type=int, default=10, help="quantas diferenças imprimir")
args = p.parse_args()
random.seed(args.semente)

FONTES = ["examples/hello.titan", "examples/nucleo.titan", "examples/compostos.titan",
          "examples/lexer.titan", "examples/dados.titan", "selfhost/ast.titan"]
PECAS = ["(", ")", "{", "}", "[", "]", ",", ".", ":", "=", "==", "..", "#", "end", "then", "do",
         "local", "function", "return", "if", "nil", "1", "1.5", "\"", "\"x\"", "x", "integer",
         "float", "string", "-", "+", "*", "/", "//", " ", "\n", "\t", "ç", "--", "record", "enum",
         "match", "with", "for", "in", "as", "value", "@", "$", "0x", "1e9"]

dir_trabalho = tempfile.mkdtemp(prefix="oraculo-selfhost-")
try:
    r = subprocess.run([args.titanc, "--alvo", "ambos", "--node", "--manifesto",
                        os.path.join(RAIZ, "selfhost"), "--out", dir_trabalho], capture_output=True)
    if r.returncode != 0:
        sys.exit("titanc falhou:\n" + r.stderr.decode(errors="replace"))
    rust = os.path.join(dir_trabalho, "titanself")
    node = os.path.join(dir_trabalho, "build", "titanself", "cliente", "src", "titanself.js")
    os.makedirs(os.path.join(dir_trabalho, "mut"))
    casos = []
    for f in FONTES:
        with open(os.path.join(RAIZ, f), encoding="utf-8") as arq:
            texto = arq.read()
        linhas = texto.split("\n")
        for k in range(args.por_fonte):
            op = random.random()
            if op < 0.3:
                i = random.randrange(len(linhas))
                m = "\n".join(linhas[:i] + linhas[i + 1:])
            elif op < 0.5:
                i, j = random.randrange(len(linhas)), random.randrange(len(linhas))
                m = "\n".join(linhas[:i] + [linhas[j]] + linhas[i:])
            else:
                m = texto
                for _ in range(random.randint(1, 3)):
                    i = random.randrange(len(m) + 1)
                    m = m[:i] + random.choice(PECAS) + m[i + random.choice([0, 0, 1, 2]):]
            nome = os.path.join(dir_trabalho, "mut", f"{os.path.basename(f)[:-6]}_{k:03d}.titan")
            with open(nome, "w", encoding="utf-8") as arq:
                arq.write(m)
            casos.append(nome)

    def um(nome):
        difs = []
        for modo in (["--tokens"], ["--arvore"], []):
            r = subprocess.run([rust] + modo + [nome], capture_output=True)
            j = subprocess.run(["node", node] + modo + [nome], capture_output=True)
            if (r.stdout, r.stderr, r.returncode) != (j.stdout, j.stderr, j.returncode):
                difs.append((nome, modo, r, j))
        return difs, r.returncode

    with ThreadPoolExecutor(os.cpu_count() or 4) as ex:
        res = list(ex.map(um, casos))
    difs = [d for o, _ in res for d in o]
    passam = sum(1 for _, c in res if c == 0)
    print(f"{len(casos)} mutantes x 3 modos: {len(difs)} diferenças "
          f"({passam} mutantes passam pelo checker, {len(casos) - passam} param com erro)")
    for nome, modo, r, j in difs[:args.mostra]:
        print("----", os.path.basename(nome), modo)
        print("  rust:", r.returncode, (r.stdout[-300:] + r.stderr).decode(errors="replace").strip()[-300:])
        print("  node:", j.returncode, (j.stdout[-300:] + j.stderr).decode(errors="replace").strip()[-300:])
    sys.exit(1 if difs else 0)
finally:
    shutil.rmtree(dir_trabalho, ignore_errors=True)
