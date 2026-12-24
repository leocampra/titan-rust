#!/usr/bin/env python3
"""Oráculo JSON Rust × Node (T123, ADR 0036).

Compila `oj.titan` com `titanc --alvo ambos --node`, gera milhares de entradas
JSON (casos à mão, floats aleatórios, mutações byte a byte e valores
estruturados com tipos trocados) e confere que o binário Rust e o Node dão o
mesmo stdout, o mesmo stderr e o mesmo código de saída.

A única diferença aceita é a do ADR 0036: um integer além de ±(2^53 − 1),
que o Rust lê e o JavaScript recusa com erro.

Rodar de novo ao mexer no `js/json.js` ou ao trocar a versão do `serde_json`
ou do `serde_path_to_error` (fixadas no `crates/titan-json/Cargo.toml`):

    cargo build -p titanc
    python3 crates/titan-cliente/oraculo/json/oraculo.py [--semente N] [--mostra N]
"""

import argparse, json, os, random, shutil, struct, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

AQUI = os.path.dirname(os.path.abspath(__file__))
RAIZ = os.path.abspath(os.path.join(AQUI, "..", "..", "..", ".."))

p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
p.add_argument("--titanc", default=os.path.join(RAIZ, "target", "debug", "titanc"))
p.add_argument("--semente", type=int, default=7)
p.add_argument("--mostra", type=int, default=20, help="quantas diferenças imprimir")
p.add_argument("--dir", help="diretório de trabalho (padrão: um temporário, apagado no fim)")
args = p.parse_args()
random.seed(args.semente)

casos = []
def add(tipo, texto): casos.append((tipo, texto))

sementes = {
 "item": ['{"nome":"x","qtd":2,"preco":1.5}', '{"nome":"lápis"}', '["a",3,null]', '["a"]', '{"qtd":1,"nome":"b","extra":[1,{"z":null}]}',
          '{"nome":"a","nome":"b"}', '{"preco":2}', '{"nome":null}', ' { "nome" : "x" , "qtd" : -7 } ', '{"nome":"x","qtd":1e2}', '{"nome":"x","qtd":"a at line 9"}', '{"nome":"x","qtd":9007199254740993}', '{"nome":"x","qtd":9007199254740993,"preco":"a"}',
          '["x",9007199254740993,1]', '{"qtd":9007199254740993}'],
 "forma": ['{"tipo":"Ponto"}', '{"tipo":"Circulo","dados":2.5}', '{"dados":2.5,"tipo":"Circulo"}', '{"tipo":"Ret","dados":[1,2]}',
           '{"dados":[1,2],"tipo":"Ret"}', '{"tipo":"Grupo","dados":[{"tipo":"Ponto"},{"dados":3,"tipo":"Circulo"}]}',
           '{"dados":[{"tipo":"Ponto"},{"dados":"x","tipo":"Circulo"}],"tipo":"Grupo"}', '{"tipo":"Talvez"}', '{"tipo":"Talvez","dados":null}',
           '{"tipo":"Talvez","dados":4}', '{"tipo":"Rotulos","dados":{"1":"a","22":"b"}}', '{"dados":{"1":"a"},"tipo":"Rotulos"}',
           '["Circulo",1.5]', '["Ponto",null]', '{"tipo":{"Ponto":null}}', '{"tipo":"Ponto","dados":null}', '{"tipo":"Ponto","dados":[]}',
           '{"x":1,"tipo":"Ponto","y":2}', '{"tipo":"Ponto","tipo":"Ponto"}', '{"dados":1,"dados":2}', '{"tipo":"Nada"}', '{"tipo":5}',
           '{"dados":{},"tipo":"Ponto"}', '{"dados":[1,2,3],"tipo":"Ret"}', '{"tipo":"Ret","dados":[1]}', '{"dados":[1],"tipo":"Ret"}',
           '{"tipo":{"Ponto":1}}', '{"tipo":{"Ponto":{}}}', '{"tipo":{"Circulo":null}}', '{"tipo":{"Ponto":null,"x":1}}', '{"tipo":{}}', '{"tipo":["Ponto"]}',
           '{"dados":null,"tipo":{"Ponto":null}}', '{"dados":{},"tipo":"Talvez"}', '{"dados":null,"tipo":"Talvez"}', '{"dados":[null],"tipo":"Grupo"}',
           '{"dados":{"9007199254740993":"a"},"tipo":"Rotulos"}', '{"dados":{"x":"a"},"tipo":"Rotulos"}', '{"dados":[[1]],"tipo":"Grupo"}',
           '{"tipo":{}}', '{"tipo":{', '{"tipo":{"Ponto"', '{"tipo":{"Ponto" null}}', '{"tipo":{"Zz at line 4":null}}', '{"tipo":"Zz at line 4"}',
           '{"tipo":{"Circulo":1}}', '{"tipo":{"Ponto":null},"dados":1}', '{"tipo":{"Ponto":null} ,}', '{"tipo":{"Ponto":null}x}', '{"tipo":{"Ponto":null,}}'],
 "pedido": ['{"cliente":"ana","itens":[{"nome":"x"},{"nome":"y","qtd":3,"preco":9.99}],"tags":{"a":1,"b":-2},"forma":{"tipo":"Ret","dados":[1,2]},"ativo":true,"nota":7.5}',
            '{"cliente":"b","itens":[],"tags":{},"forma":{"dados":{"7":"x"},"tipo":"Rotulos"},"ativo":false,"nota":0}',
            '{"cliente":"c","itens":[{"nome":1}],"tags":{},"forma":{"tipo":"Ponto"},"ativo":true,"nota":1}',
            '{"cliente":"d","itens":[["z",2,null]],"tags":{"k":1.5},"forma":{"tipo":"Ponto"},"ativo":true,"nota":1}'],
 "mapa": ['{"1":"a","-2":"b","3":"c"}', '{}', '{"x":"a"}', '{"1.5":"a"}', '{" 1":"a"}', '{"1 ":"a"}', '{"-":"a"}', '{"9223372036854775808":"a"}',
          '{"-9223372036854775808":"a"}', '{"-0":"a"}', '{"01":"a"}', '{"1":"a","1":"b"}', '{"1":2}', '[]'],
 "inteiro": ['0', '-0', '7', '-7', '9007199254740991', '9007199254740992', '-9007199254740991', '9223372036854775807', '9223372036854775808',
             '-9223372036854775808', '-9223372036854775809', '18446744073709551615', '18446744073709551616', '1.0', '1e3', '01', '-', '--1', '+1',
             '"5"', 'true', 'null', '[1]', '{"a":1}', ' 5 ', '5 6', '1e', '1e+', '1.e3', '.5', '0x10', 'NaN', 'Infinity', '"a\\nb\\t\\"c\\\\"', '"ç̃ ​\u0007"'],
 "float": ['0', '-0', '0.0', '-0.0', '1', '1.5', '0.1', '0.3', '1e308', '1e309', '-1e309', '1e-324', '4.9e-324', '2.2250738585072014e-308',
           '1.7976931348623157e308', '1.7976931348623159e308', '123456789012345678901234567890', '0.000001', '1e21', '1e22', '1e16', '9007199254740993',
           '1e2147483647', '1e2147483648', '0e99999999999', '1e-99999999999', '1.00000000000000000000000000001', '3.141592653589793238462643383279',
           '18446744073709551615.5', '18446744073709551616e-20', '1E5', '1e+5', '1e-5', '1.5e-7', '-1.5E+300', '"1.5"', '[]', '1.5.5', '1..5'],
 "texto": ['"abc"', '""', '"a\\u00e7\\u00E7"', '"\\ud83d\\ude00"', '"\\ud83d"', '"\\ud83dx"', '"\\ud83d\\u0041"', '"\\ude00"', '"\\u12"', '"\\u12g4"',
           '"\\x"', '"\\/\\b\\f\\n\\r\\t"', '"tab\there"', '"nl\nhere"', '"del\x7f"', '"ç ã 😀 ́"', '"abc', '"\\', '"\\u', 'abc', '"a"b', '"  "'],
 "lista": ['[1,2.5,null,-0,1e3]', '[]', '[,]', '[1,]', '[1 2]', '[null', '[', '[[1]]', '[1,null,]', ' [ 1 , 2 ] '],
}
for tipo, ss in sementes.items():
    for s in ss:
        add(tipo, s)
BOM = chr(0xfeff)
for t in [BOM + '"a"', '"' + BOM + 'a"', '"x' + BOM + '"', '"\\n' + BOM + '"', '"\\ufeff"', '"\\ufeffa"']:
    add("texto", t)
add("item", '{"nome":"' + BOM + 'x"}')
add("forma", '{"tipo":"' + BOM + 'Ponto"}')
# profundidade
for n in (126, 127, 128, 129, 200):
    add("lista", "[" * n + "]" * n)
    add("forma", '{"tipo":"Grupo","dados":' + "[" * n + "]" * n + "}")
    add("pedido", '{"cliente":"x","itens":[],"tags":{},"ativo":true,"nota":1,"forma":{"tipo":"Grupo","dados":[' + '{"tipo":"Grupo","dados":[' * n + ']}' * n + ']}}')
# floats aleatórios
def rnd_double():
    while True:
        x = struct.unpack("<d", struct.pack("<Q", random.getrandbits(64)))[0]
        if x == x and x not in (float("inf"), float("-inf")):
            return x
for _ in range(400):
    x = rnd_double()
    add("float", repr(x))
    add("float", "%.25e" % x)
    add("float", "%.17g" % x)
for _ in range(200):
    add("float", "%.*f" % (random.randint(0, 25), random.uniform(-1e6, 1e6)))
    add("float", str(random.randint(0, 10**random.randint(1, 40))) + random.choice(["", ".5", "e-3", "e10", ".000001e+4"]))
    add("inteiro", str(random.randint(-2**64, 2**64)))
# mutações
interessantes = list('{}[]",:0123456789.eE+- \n\t\\ux') + ['ç', '\x01', 'null', 'true', '1e999', '"tipo"', '"dados"']
for tipo, ss in sementes.items():
    for s in ss:
        for i in range(len(s)):
            if random.random() < 0.5: add(tipo, s[:i])
        for _ in range(25):
            i = random.randrange(len(s) + 1)
            op = random.random()
            c = random.choice(interessantes)
            if op < 0.33: m = s[:i] + c + s[i:]
            elif op < 0.66: m = s[:i] + s[i+1:]
            else: m = s[:i] + c + s[i+1:]
            add(tipo, m)

# ---- gerador estrutural
def ws():
    return random.choice(["", "", "", " ", "\n", "\t ", "\r\n"])
def obj(pares):
    pares = list(pares)
    random.shuffle(pares)
    return "{" + ws() + ("," + ws()).join(f'{json.dumps(k)}{ws()}:{ws()}{v}' for k, v in pares) + ws() + "}"
def arr(itens):
    return "[" + ws() + ("," + ws()).join(itens) + ws() + "]"
def errado():
    return random.choice(['null', 'true', '1', '-2', '1.5', '"s"', '[]', '{}', '[1]', '{"a":1}', '9007199254740993', '-0', '1e999'])
def troca(f):
    return errado() if random.random() < 0.04 else f()
def g_int(): return str(random.choice([0, 1, -1, random.randint(-10**6, 10**6), random.randint(-2**53, 2**53)]))
def g_float(): return random.choice([g_int(), repr(random.uniform(-1e3, 1e3)), repr(rnd_double()), "%.3e" % random.uniform(-1e20, 1e20)])
def g_str(): return json.dumps(random.choice(["", "a", "ação", "😀", "a\"b", "\\", "\u0001", "x" * 30]), ensure_ascii=random.random() < 0.5)
def g_item():
    pares = [("nome", troca(g_str))]
    if random.random() < 0.7: pares.append(("qtd", troca(g_int)))
    if random.random() < 0.6: pares.append(("preco", troca(lambda: random.choice(["null", g_float()]))))
    if random.random() < 0.1: pares.append(("extra", errado()))
    if random.random() < 0.05: pares.append(random.choice(pares))
    if random.random() < 0.05: pares = pares[1:]
    if random.random() < 0.1:
        return arr([v for _, v in sorted(pares, key=lambda kv: ["nome", "qtd", "preco", "extra"].index(kv[0]))][:random.randint(0, 4)])
    return obj(pares)
def g_forma(prof=0):
    v = random.choice(["Ponto", "Circulo", "Ret", "Grupo", "Talvez", "Rotulos"] + (["Zz"] if random.random() < 0.05 else []))
    dados = {
        "Ponto": lambda: "null",
        "Circulo": g_float,
        "Ret": lambda: arr([g_float() for _ in range(random.choice([2, 2, 2, 1, 3]))]),
        "Grupo": lambda: arr([g_forma(prof + 1) for _ in range(random.randint(0, 3 if prof < 3 else 0))]),
        "Talvez": lambda: random.choice(["null", g_int()]),
        "Rotulos": lambda: obj([(str(random.randint(-99, 99)), g_str()) for _ in range(random.randint(0, 3))]),
        "Zz": lambda: "null",
    }[v]
    pares = [("tipo", json.dumps(v))]
    if v != "Ponto" or random.random() < 0.3:
        if random.random() < 0.93: pares.append(("dados", troca(dados)))
    if random.random() < 0.05: pares.append(("outro", errado()))
    if random.random() < 0.08: return arr([json.dumps(v), dados()])
    return troca(lambda: obj(pares))
def g_pedido():
    pares = [("cliente", troca(g_str)), ("itens", troca(lambda: arr([g_item() for _ in range(random.randint(0, 3))]))),
             ("tags", troca(lambda: obj([(random.choice(["a", "b", "c", "ç"]) + str(i), g_int()) for i in range(random.randint(0, 3))]))),
             ("forma", g_forma()), ("ativo", troca(lambda: random.choice(["true", "false"]))), ("nota", troca(g_float))]
    if random.random() < 0.05: pares.pop(random.randrange(len(pares)))
    return obj(pares)

for _ in range(1500):
    add("pedido", g_pedido())
    add("forma", g_forma())
    add("item", g_item())
    add("mapa", obj([(random.choice([str(random.randint(-2**63, 2**63)), str(random.randint(-9, 9)), "x", "1.0", "-"]), g_str()) for _ in range(random.randint(0, 3))]))

dir_trabalho = args.dir or tempfile.mkdtemp(prefix="oraculo-json-")
try:
    shutil.copy(os.path.join(AQUI, "oj.titan"), dir_trabalho)
    r = subprocess.run([args.titanc, "--alvo", "ambos", "--node", "--out", dir_trabalho,
                        os.path.join(dir_trabalho, "oj.titan")], capture_output=True)
    if r.returncode != 0:
        sys.exit("titanc falhou:\n" + r.stderr.decode(errors="replace"))
    rust = os.path.join(dir_trabalho, "oj")
    node = os.path.join(dir_trabalho, "build", "oj", "cliente", "src", "oj.js")
    os.makedirs(os.path.join(dir_trabalho, "casos"), exist_ok=True)
    arquivos = []
    for n, (tipo, texto) in enumerate(casos):
        nome = os.path.join(dir_trabalho, "casos", f"{n:05d}.json")
        with open(nome, "w", encoding="utf-8") as f:
            f.write(texto)
        arquivos.append((tipo, nome))

    def um(par):
        tipo, nome = par
        r = subprocess.run([rust, tipo, nome], capture_output=True)
        j = subprocess.run(["node", node, tipo, nome], capture_output=True)
        if (r.stdout, r.stderr, r.returncode) == (j.stdout, j.stderr, j.returncode):
            return None
        if r.returncode == 0 and b"o maior inteiro exato no JavaScript" in j.stderr:
            return "esperada"
        return (tipo, nome, r, j)

    with ThreadPoolExecutor(os.cpu_count() or 4) as ex:
        todos = list(ex.map(um, arquivos))
    esperadas = sum(1 for d in todos if d == "esperada")
    difs = [d for d in todos if d and d != "esperada"]
    print(f"{len(arquivos)} casos, {len(difs)} diferenças, "
          f"{esperadas} divergências esperadas (integer além de 2^53, ADR 0036)")
    for tipo, nome, r, j in difs[:args.mostra]:
        with open(nome, encoding="utf-8", errors="replace") as f:
            print("----", tipo, repr(f.read()[:200]))
        print("  rust:", r.returncode, (r.stdout + r.stderr).decode(errors="replace").strip()[:300])
        print("  node:", j.returncode, (j.stdout + j.stderr).decode(errors="replace").strip()[:300])
    sys.exit(1 if difs else 0)
finally:
    if not args.dir:
        shutil.rmtree(dir_trabalho, ignore_errors=True)
