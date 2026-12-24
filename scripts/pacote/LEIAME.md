# Titan

Uma linguagem tipada, em português, e um framework web que gera um executável só.

## Instalar

Precisa de Linux, ou do Windows com o WSL, e de uns 3 GB livres.

```sh
sudo apt install build-essential curl
# o Rust, sem a documentação; depois, abra outro terminal
curl https://sh.rustup.rs -sSf | sh -s -- --profile minimal --default-toolchain none
./instalar.sh
code --install-extension titan-vscode.vsix # o editor (opcional)
```

Deixe esta pasta onde está: os programas compilados usam os fontes dela.

## Começar

```sh
titan novo ola
cd ola
titan servir        # abra http://127.0.0.1:8000
```

Os exemplos ficam em `examples/`, e a documentação, em `docs/`. O `import data`
(tabelas com o Polars) não vem neste pacote.
