#!/usr/bin/env python3
"""Roda as aulas do curso como um aluno rodaria, e confere o que elas prometem.

O roteiro é a única fonte: este programa lê os `aulas/aula-NN-*.md` em ordem,
escreve os arquivos, faz as mudanças, roda os comandos, sobe o servidor, abre as
páginas e compara a saída com a que está escrita. Se uma aula deixa de
funcionar com o Titan de agora, ele diz qual e onde.

    curso/conferir.py              todas as aulas
    curso/conferir.py 16 17        só essas (a partir do projeto da aula anterior)
    curso/conferir.py 16-          da 16 em diante
    curso/conferir.py --entregar   depois de conferir, junta o projeto de cada
                                   aula em target/curso/codigo-das-aulas.zip

O que ele entende num roteiro:

    ```sh                 comandos, rodados na pasta em que o aluno está
    ```saida              o que o comando de cima mostra: cada linha tem de
                          aparecer, nesta ordem; `...` vale por qualquer coisa
    ```titan src/x.titan  o arquivo inteiro (também html, css, toml, svg...)
    ```diff src/x.titan   uma mudança: as linhas sem sinal e com `-` são
                          procuradas no arquivo, e as com `+` entram

    <!-- falha -->        o comando seguinte tem de dar erro
    <!-- guarda -->       começa um "erro de propósito"
    <!-- desfaz -->       volta os arquivos ao que eram antes do "erro de propósito"
    <!-- pula -->         o bloco seguinte é só para a gravação (instalar, abrir o editor)
    <!-- abre /caminho 200 "tem isto" !"não tem isto" -->
    <!-- envia /pagina -> /acao {"campo": "valor"} 303 /destino -->
                          abre a página, preenche o formulário daquela ação e o
                          envia; `arquivo:campo` manda um arquivo
    <!-- captura nome /caminho regex -->   guarda um pedaço da página: `{nome}`
                          vale nos endereços das conferências seguintes
    <!-- registro "texto" -->     o terminal do `titan servir` mostrou isto
    <!-- sai -->              o navegador esquece os cookies
    <!-- copia origem destino -->   um arquivo de curso/arquivos/ para o projeto
"""
import html
import json
import os
import pathlib
import re
import shutil
import signal
import ssl
import subprocess
import sys
import time
import urllib.parse
import uuid
import zipfile
from http.client import HTTPConnection, HTTPSConnection

AQUI = pathlib.Path(__file__).resolve().parent
RAIZ = AQUI.parent
TRABALHO = RAIZ / "target/curso"
PORTA = 8000
SEGREDO_DE_ESTUDO = "so-para-estudar-gere-o-seu-com-openssl-rand-base64-48"


class Falhou(Exception):
    pass


def blocos(texto):
    """Os blocos de código e os comentários de conferência, com a linha."""
    padrao = re.compile(r"^```([^\n`]*)\n(.*?)^```\s*$|<!--\s*(.*?)\s*-->", re.S | re.M)
    for m in padrao.finditer(texto):
        linha = texto.count("\n", 0, m.start()) + 1
        if m[3] is not None:
            yield linha, "#", m[3]
        else:
            yield linha, m[1].strip(), m[2]


def aplica(original, mudanca, onde):
    """Uma mudança: cada trecho separado por uma linha `@@` é procurado e trocado."""
    texto = original
    for trecho in re.split(r"^@@.*\n", mudanca, flags=re.M):
        if not trecho.strip():
            continue
        antes, depois = [], []
        for linha in trecho.rstrip("\n").split("\n"):
            sinal, resto = linha[:1], linha[1:]
            if sinal not in ("+", "-", " ", ""):
                raise Falhou(f"{onde}: linha de mudança sem espaço, + ou -: {linha!r}")
            if sinal != "+":
                antes.append(resto)
            if sinal != "-":
                depois.append(resto)
        velho, novo = "\n".join(antes) + "\n", "\n".join(depois) + "\n"
        vezes = ("\n" + texto).count("\n" + velho)
        if vezes != 1:
            raise Falhou(f"{onde}: o trecho aparece {vezes} vezes no arquivo:\n{velho}")
        i = ("\n" + texto).index("\n" + velho)
        texto = texto[:i] + novo + texto[i + len(velho):]
    return texto


def confere_saida(esperada, obtida):
    resto = obtida
    for linha in esperada.strip("\n").split("\n"):
        linha = linha.strip()
        if linha in ("", "..."):
            continue
        padrao = ".*?".join(re.escape(p) for p in linha.split("..."))
        m = re.search(padrao, resto)
        if not m:
            raise Falhou(f"a saída não tem, nesta ordem:\n  {linha}\nsaiu:\n{obtida}")
        resto = resto[m.end():]


class Aluno:
    """A máquina do aluno: a pasta, as variáveis do terminal e o servidor."""

    def __init__(self, casa, no_ar=None):
        # `no_ar` é o sistema já publicado (curso/conferir-no-ar.sh); sem ele, o
        # do `titan servir` da aula.
        self.no_ar = no_ar
        self.casa = self.pasta = casa
        self.ambiente = {
            k: v for k, v in os.environ.items() if not k.startswith("TITAN_") and k not in ("CDPATH", "OLDPWD")
        }
        self.ambiente.update({
            "PATH": f"{RAIZ}/target/release:{self.ambiente['PATH']}",
            # O `~` do roteiro é a pasta desta conferência, e não a de quem roda.
            "HOME": str(casa),
            "CARGO_HOME": os.environ.get("CARGO_HOME", os.path.expanduser("~/.cargo")),
            "RUSTUP_HOME": os.environ.get("RUSTUP_HOME", os.path.expanduser("~/.rustup")),
            "TITAN_TARGET_DIR": str(TRABALHO / "alvo"),
            "CARGO_NET_OFFLINE": "true", "CARGO_TERM_COLOR": "never", "LC_ALL": "C.UTF-8",
        })
        self.servidor = None
        self.mudou = True
        self.biscoitos = {}
        self.guardados = None
        self.capturas = {}
        self.saida = ""

    # Os comandos.

    def roda(self, comandos, deve_falhar):
        antes, servir, depois = comandos.partition("titan servir\n")
        if servir:
            # O servidor fica num terminal, e o resto do bloco, no outro.
            if antes.strip():
                self.roda(antes, deve_falhar)
            self.sobe()
            if depois.strip():
                self.roda(depois, deve_falhar)
                self.mudou = False
            return
        fim = self.casa / ".fim"
        script = f"set -e\n{comandos}\n{{ pwd; export -p; }} > {fim}\n"
        fim.unlink(missing_ok=True)
        r = subprocess.run(["bash", "-c", script], cwd=self.pasta, env=self.ambiente, text=True,
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=300)
        self.saida = r.stdout
        if (r.returncode != 0) != deve_falhar:
            raise Falhou(f"o comando {'não falhou' if deve_falhar else 'falhou'}:\n{comandos.strip()}\n{r.stdout}")
        if fim.exists():
            pasta, _, resto = fim.read_text().partition("\n")
            self.pasta = pathlib.Path(pasta)
            for nome, valor in re.findall(r'^declare -x (\w+)="((?:[^"\\]|\\.)*)"$', resto, re.M | re.S):
                self.ambiente[nome] = re.sub(r"\\(.)", r"\1", valor)
            fim.unlink()
        self.mudou = True

    def sobe(self):
        self.para()
        self.registro = open(self.casa / ".servidor.log", "w+")
        self.servidor = subprocess.Popen(["titan", "servir"], cwd=self.pasta, env=self.ambiente,
                                         stdout=self.registro, stderr=subprocess.STDOUT, start_new_session=True)
        limite = time.monotonic() + 180
        while time.monotonic() < limite:
            try:
                if self.pede("GET", "/_titan/pronto", conta=False)[0] == 200:
                    self.mudou = False
                    return
            except OSError:
                pass
            if self.servidor.poll() is not None:
                break
            time.sleep(0.15)
        raise Falhou("o servidor não subiu:\n" + self.log())

    def log(self):
        self.registro.flush()
        return (self.casa / ".servidor.log").read_text()

    def para(self):
        if self.servidor:
            try:
                os.killpg(self.servidor.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            self.servidor.wait()
            self.servidor = None

    # O navegador.

    def pede(self, metodo, caminho, corpo=None, cabecalhos=None, conta=True):
        if self.no_ar:
            c = HTTPSConnection(self.no_ar, timeout=20, context=ssl._create_unverified_context())
        else:
            c = HTTPConnection("127.0.0.1", PORTA, timeout=20)
        cab = {"Accept": "text/html", **(cabecalhos or {})}
        if conta and self.biscoitos:
            cab["Cookie"] = "; ".join(f"{k}={v}" for k, v in self.biscoitos.items())
        c.request(metodo, caminho, corpo, cab)
        r = c.getresponse()
        texto = r.read().decode("utf-8", "replace")
        for b in r.headers.get_all("Set-Cookie") or []:
            nome, _, valor = b.split(";")[0].partition("=")
            self.biscoitos[nome] = valor
        return r.status, r.headers.get("Location"), texto

    def abre(self, caminho):
        if self.mudou and not self.no_ar:
            # O `titan servir` do aluno recompila ao salvar; aqui, a cada mudança,
            # ele sobe de novo, para a conferência não pegar a versão de antes.
            if not self.servidor:
                raise Falhou("a aula abre uma página sem `titan servir`")
            self.sobe()
        return self.pede("GET", caminho)

    def troca(self, texto):
        for nome, valor in self.capturas.items():
            texto = texto.replace(f"{{{nome}}}", valor)
        return texto

    def envia(self, pagina, acao, campos):
        _, _, texto = self.abre(pagina)
        formularios = re.findall(r"<form\b.*?</form>", texto, re.S)
        do_envio = [f for f in formularios if f'action="{html.escape(acao)}"' in f]
        if not do_envio:
            raise Falhou(f"{pagina} não tem um formulário para {acao}:\n{texto}")
        formulario = do_envio[0]
        for nome in campos:
            nome = nome.removeprefix("arquivo:")
            if f'name="{nome}"' not in formulario:
                raise Falhou(f"o formulário de {pagina} não tem o campo '{nome}'")
        dados = {html.unescape(n): html.unescape(v) for n, v in
                 re.findall(r'<input type="hidden" name="([^"]+)" value="([^"]*)"', formulario)}
        dados.update(campos)
        if 'enctype="multipart/form-data"' in formulario:
            fronteira = uuid.uuid4().hex
            partes = []
            for nome, valor in dados.items():
                if nome.startswith("arquivo:"):
                    # Um arquivo que a aula criou, ou um dos de curso/arquivos/.
                    arquivo = self.pasta / valor
                    if not arquivo.exists():
                        arquivo = AQUI / "arquivos" / valor
                    partes.append((f'name="{nome[8:]}"; filename="{arquivo.name}"\r\nContent-Type: image/png', arquivo.read_bytes()))
                else:
                    partes.append((f'name="{nome}"', valor.encode()))
            corpo = b"".join(f"--{fronteira}\r\nContent-Disposition: form-data; {c}\r\n\r\n".encode() + v + b"\r\n" for c, v in partes)
            corpo += f"--{fronteira}--\r\n".encode()
            tipo = f"multipart/form-data; boundary={fronteira}"
        else:
            corpo, tipo = urllib.parse.urlencode(dados), "application/x-www-form-urlencoded"
        origem = f"https://{self.no_ar}" if self.no_ar else f"http://127.0.0.1:{PORTA}"
        return self.pede("POST", acao, corpo, {"Content-Type": tipo, "Origin": origem})

    # Os arquivos.

    def escreve(self, caminho, texto):
        alvo = self.pasta / caminho
        if self.guardados is not None:
            self.guardados.setdefault(alvo, alvo.read_text() if alvo.exists() else None)
        alvo.parent.mkdir(parents=True, exist_ok=True)
        alvo.write_text(texto)
        self.mudou = True

    def desfaz(self):
        for alvo, texto in (self.guardados or {}).items():
            alvo.unlink() if texto is None else alvo.write_text(texto)
        self.guardados = None
        self.mudou = True


def confere_resposta(resposta, esperado, onde):
    status, destino, texto = resposta
    partes = re.findall(r'(!?)"((?:[^"\\]|\\.)*)"|(\S+)', esperado)
    soltas = [p[2] for p in partes if p[2]]
    if soltas and str(status) != soltas[0]:
        raise Falhou(f"{onde}: esperava {soltas[0]}, veio {status}\n{texto[-3000:]}")
    if len(soltas) > 1 and destino != soltas[1]:
        raise Falhou(f"{onde}: esperava ir para {soltas[1]}, foi para {destino}")
    limpo = html.unescape(re.sub(r"<!-- *-->", "", texto)).replace("\u00a0", " ")
    for nao, trecho, solta in partes:
        if solta:
            continue
        trecho = trecho.replace('\\"', '"')
        if (trecho in limpo or trecho in texto) == bool(nao):
            raise Falhou(f"{onde}: a página {'tem' if nao else 'não tem'} {trecho!r}\n{limpo[-3000:]}")


def confere(aula, aluno):
    pula = falha = False
    for linha, tipo, corpo in blocos(aula.read_text()):
        onde = f"{aula.name}:{linha}"
        try:
            if tipo == "#":
                comando, _, resto = aluno.troca(corpo).partition(" ")
                if comando == "pula":
                    pula = True
                elif comando == "falha":
                    falha = True
                elif comando == "guarda":
                    aluno.guardados = {}
                elif comando == "desfaz":
                    aluno.desfaz()
                elif comando == "copia":
                    origem, destino = resto.split()
                    (aluno.pasta / destino).parent.mkdir(parents=True, exist_ok=True)
                    shutil.copy(AQUI / "arquivos" / origem, aluno.pasta / destino)
                    aluno.mudou = True
                elif comando == "abre":
                    caminho, _, esperado = resto.partition(" ")
                    confere_resposta(aluno.abre(caminho), esperado, caminho)
                elif comando == "envia":
                    m = re.match(r"(\S+) -> (\S+) (\{.*?\}) ?(.*)$", resto, re.S)
                    pagina, acao, campos, esperado = m.groups()
                    resposta = aluno.envia(pagina, acao, json.loads(campos))
                    try:
                        confere_resposta(resposta, esperado, acao)
                    except Falhou as e:
                        # Os erros do formulário dizem por que ele não passou.
                        volta = aluno.pede("GET", resposta[1])[2] if resposta[1] else ""
                        erros = re.findall(r'<[^>]*class="titan-erro[^>]*>[^<]+', volta)
                        raise Falhou("\n".join([str(e), *erros])) from None
                elif comando == "captura":
                    nome, caminho, regex = resto.split(" ", 2)
                    m = re.search(regex, html.unescape(aluno.abre(caminho)[2]))
                    if not m:
                        raise Falhou(f"{caminho} não tem {regex}")
                    aluno.capturas[nome] = m[1]
                elif comando == "registro":
                    time.sleep(0.6)
                    confere_saida(resto.strip().strip('"'), aluno.log())
                elif comando == "sai":
                    aluno.biscoitos = {}
                continue
            if pula:
                pula = False
                continue
            nome, _, caminho = tipo.partition(" ")
            if nome == "sh" and not caminho:
                aluno.roda(corpo, falha)
                falha = False
            elif nome == "saida":
                confere_saida(corpo, aluno.saida)
            elif nome == "diff" and caminho:
                alvo = aluno.pasta / caminho
                if not alvo.exists():
                    raise Falhou(f"o arquivo {caminho} não existe")
                aluno.escreve(caminho, aplica(alvo.read_text(), corpo, caminho))
            elif caminho:
                aluno.escreve(caminho, corpo)
        except Falhou as e:
            raise Falhou(f"{onde}\n{e}") from None


def fotografa(casa, destino):
    shutil.rmtree(destino, ignore_errors=True)
    shutil.copytree(casa, destino, ignore=shutil.ignore_patterns("build", ".titan", ".servidor.log", ".fim"))


def e_fonte(arquivo, projeto):
    """Vai no código entregue: nem banco, nem foto enviada, nem o compilado."""
    pedacos = arquivo.relative_to(projeto).parts
    if pedacos[0] == "arquivos" or "build" in pedacos or ".db" in arquivo.name:
        return False
    with open(arquivo, "rb") as f:
        return f.read(4) != b"\x7fELF"


def main():
    pedidos = sys.argv[1:]
    entregar = "--entregar" in pedidos
    pedidos = [p for p in pedidos if p != "--entregar"]
    aulas = sorted((AQUI / "aulas").glob("aula-*.md"))
    numero = lambda a: int(a.name.split("-")[1])
    escolhidas = set()
    for p in pedidos:
        inicio, traco, fim = p.partition("-")
        escolhidas |= set(range(int(inicio), int(fim or 99) + 1)) if traco else {int(inicio)}
    fotos = TRABALHO / "aulas"
    fotos.mkdir(parents=True, exist_ok=True)
    casa = TRABALHO / "aluno"
    ultima = None
    for aula in aulas:
        n = numero(aula)
        if escolhidas and n not in escolhidas:
            continue
        if ultima != n - 1 or ultima is None:
            # Começa do projeto como a aula anterior o deixou.
            antes = fotos / f"{n - 1:02}"
            shutil.rmtree(casa, ignore_errors=True)
            if antes.exists():
                shutil.copytree(antes, casa)
            else:
                casa.mkdir(parents=True)
        aluno = Aluno(casa)
        inicio = time.monotonic()
        for pasta in (casa / "curso/assistencia", casa / "curso"):
            if pasta.exists():
                aluno.pasta = pasta
                break
        try:
            if (aluno.pasta / "ambiente.sh").exists():
                # É o "deixe pronto antes de gravar" de toda aula com banco.
                aluno.roda("source ambiente.sh", False)
            confere(aula, aluno)
        except Falhou as e:
            print(f"FALHOU {e}", file=sys.stderr)
            return 1
        finally:
            aluno.para()
        fotografa(casa, fotos / f"{n:02}")
        ultima = n
        print(f"ok  aula {n:02}  {time.monotonic() - inicio:5.1f}s  {aula.stem[8:]}", flush=True)
    if entregar:
        saida = TRABALHO / "codigo-das-aulas.zip"
        with zipfile.ZipFile(saida, "w", zipfile.ZIP_DEFLATED) as z:
            for foto in sorted(fotos.iterdir()):
                projeto = foto / "curso/assistencia"
                de = projeto if projeto.exists() else foto / "curso"
                for f in sorted(de.rglob("*")):
                    if not f.is_file() or not e_fonte(f, de):
                        continue
                    nome = f"aula-{foto.name}/{f.relative_to(de)}"
                    if f.name == "ambiente.sh":
                        # O segredo sorteado nesta máquina não vai para ninguém.
                        z.writestr(nome, re.sub(r"(TITAN_SEGREDO=).+", rf"\1{SEGREDO_DE_ESTUDO}", f.read_text()))
                    else:
                        z.write(f, nome)
            z.write(AQUI / "arquivos/traefik.yml", "aula-37/traefik.yml")
        print(f"o código de cada aula: {saida}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
