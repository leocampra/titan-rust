#!/usr/bin/env bash
# O pacote de quem só vai usar o Titan (o aluno do curso, um colega): o
# compilador, a CLI, os runtimes e a extensão do editor, sem o Polars e sem a
# GPU, que pedem os repositórios vizinhos deste.
#
#   scripts/pacote.sh [arquivo.tar.gz]     (padrão: target/pacote/titan.tar.gz)
#
# Quem recebe roda `./instalar.sh` na pasta (scripts/pacote/instalar.sh).
# Fica de fora o `import data`: o que o usa precisa deste repositório inteiro.
set -euo pipefail

raiz=$(cd "$(dirname "$0")/.." && pwd)
saida=$(realpath -m "${1:-$raiz/target/pacote/titan.tar.gz}")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$raiz"

echo "== os arquivos"
# O que o Git conhece ou conheceria: nada de target/, node_modules/ ou bancos.
git ls-files -co --exclude-standard -- crates examples docs rust-toolchain.toml Cargo.toml Cargo.lock \
  ':!crates/titan-data' ':!crates/titan-gpu' ':!examples/dados.titan' ':!examples/vendas.csv' \
  | while IFS= read -r f; do [ -e "$f" ] && printf '%s\0' "$f"; done > "$tmp/lista"
mkdir "$tmp/titan"
tar cf - --null -T "$tmp/lista" | tar xf - -C "$tmp/titan"
cp scripts/pacote/instalar.sh scripts/pacote/LEIAME.md "$tmp/titan/"
chmod +x "$tmp/titan/instalar.sh"

echo "== as versões"
# Sem o Polars, sem o fork do hashbrown: a mesma versão, do crates.io, como o
# titanc faz nos programas (`sem_o_fork`, em crates/titanc/src/driver.rs).
python3 - "$tmp/titan" "$raiz" <<'PY'
import pathlib, re, subprocess, sys
pacote, raiz = map(pathlib.Path, sys.argv[1:])
toml = (pacote / "Cargo.toml").read_text()
# O patch e o comentário dele, até a próxima seção (ou o comentário dela).
novo, n = re.subn(r'(?:^#[^\n]*\n)*^\[patch\.crates-io\]\n(?:[^\n#\[][^\n]*\n)*\n?', "", toml, flags=re.M)
assert n == 1, "o [patch.crates-io] do Cargo.toml mudou de lugar"
(pacote / "Cargo.toml").write_text(novo)

versao, soma = re.search(r'const HASHBROWN: \(&str, &str\) = \("([^"]+)", "([0-9a-f]{64})"\)',
                         (raiz / "crates/titanc/src/driver.rs").read_text()).groups()
trava = (pacote / "Cargo.lock").read_text()
trava, n = re.subn(rf'(name = "hashbrown"\nversion = "{re.escape(versao)}"\nsource = ")git\+[^"]*"',
                   rf'\1registry+https://github.com/rust-lang/crates.io-index"\nchecksum = "{soma}"', trava)
assert n == 1, "o hashbrown do fork não está no Cargo.lock"
(pacote / "Cargo.lock").write_text(trava)
# O cargo tira do Cargo.lock o que o pacote não usa. Nada pode entrar.
subprocess.run(["cargo", "metadata", "--offline", "--format-version", "1"], cwd=pacote, check=True, stdout=subprocess.DEVNULL)
def pacotes(caminho):
    return set(re.findall(r'\[\[package\]\]\nname = "([^"]+)"\nversion = "([^"]+)"', caminho.read_text()))
de_fora = pacotes(pacote / "Cargo.lock") - pacotes(raiz / "Cargo.lock")
assert not de_fora, f"fora do Cargo.lock do framework: {de_fora}"
print(len(pacotes(pacote / "Cargo.lock")), "pacotes, todos do Cargo.lock do framework")
PY

echo "== a extensão do VS Code"
(cd editors/vscode && { [ -d node_modules ] || npm ci --silent; } && npm run --silent compile)
python3 - editors/vscode "$tmp/titan/titan-vscode.vsix" <<'PY'
import json, pathlib, subprocess, sys, zipfile
de, para = pathlib.Path(sys.argv[1]), sys.argv[2]
m = json.loads((de / "package.json").read_text())
# Só o que a extensão usa rodando: as dependências, sem as de desenvolvimento.
deps = subprocess.run(["npm", "ls", "--omit=dev", "--all", "--parseable"], cwd=de, check=True, capture_output=True, text=True)
pastas = [pathlib.Path(p).relative_to(de.resolve()) for p in deps.stdout.split("\n")[1:] if p]
manifesto = f'''<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011">
  <Metadata>
    <Identity Language="en-US" Id="{m["name"]}" Version="{m["version"]}" Publisher="titan"/>
    <DisplayName>{m["displayName"]}</DisplayName>
    <Description xml:space="preserve">{m["description"]}</Description>
    <Categories>{",".join(m["categories"])}</Categories>
    <Properties><Property Id="Microsoft.VisualStudio.Code.Engine" Value="{m["engines"]["vscode"]}"/></Properties>
  </Metadata>
  <Installation><InstallationTarget Id="Microsoft.VisualStudio.Code"/></Installation>
  <Dependencies/>
  <Assets><Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true"/></Assets>
</PackageManifest>
'''
tipos = '''<?xml version="1.0" encoding="utf-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension=".json" ContentType="application/json"/><Default Extension=".vsixmanifest" ContentType="text/xml"/><Default Extension=".js" ContentType="application/javascript"/><Default Extension=".md" ContentType="text/markdown"/></Types>
'''
m.setdefault("publisher", "titan")
with zipfile.ZipFile(para, "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("extension.vsixmanifest", manifesto)
    z.writestr("[Content_Types].xml", tipos)
    z.writestr("extension/package.json", json.dumps(m, indent=2, ensure_ascii=False))
    for nome in ["README.md", "language-configuration.json", "syntaxes", "out", *pastas]:
        alvo = de / nome
        for f in sorted([alvo] if alvo.is_file() else alvo.rglob("*")):
            r = f.relative_to(de)
            # As dependências de uma dependência já vêm na lista.
            if f.is_file() and f.suffix not in (".map", ".ts"):
                z.write(f, f"extension/{r}")
print(f"{pathlib.Path(para).stat().st_size // 1024} KB")
PY

mkdir -p "$(dirname "$saida")"
tar czf "$saida" -C "$tmp" titan
echo "pronto: $saida ($(du -h "$saida" | cut -f1))"
