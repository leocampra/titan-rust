# Aula 02 · Preparar o computador

**Módulo 1: A linguagem Titan** · 8 min (corte a espera da compilação)

**Ao final, o aluno** tem o Titan instalado e o VS Code entendendo os arquivos `.titan`.

**Deixe pronto antes de gravar:**
- um usuário ou uma máquina virtual **sem** Rust e sem Titan, para a tela ser igual à do aluno;
- o `titan.tar.gz` publicado no endereço que vai na descrição (gere com `scripts/pacote.sh`);
- no Windows, o WSL com Ubuntu já instalado.

## Abertura

> Hoje a gente instala três coisas: o Rust, que o Titan usa por baixo; o Titan; e a extensão do editor. Você faz isso uma vez só.

## 1. O terminal

**Tela:** o terminal do Linux ou, no Windows, o do Ubuntu no WSL.

> O curso usa Linux. No Windows, use o WSL, que é um Linux dentro do Windows: abra o PowerShell como administrador, digite `wsl --install` e reinicie. Daqui para a frente, tudo é no terminal do Ubuntu.

**Nota para você:** o curso foi conferido em Linux e em WSL. Em Mac ninguém testou ainda: diga isso, para o aluno de Mac não perder tempo.

## 2. O Rust

<!-- pula -->
```sh
sudo apt update
sudo apt install build-essential curl
curl https://sh.rustup.rs -sSf | sh -s -- --profile minimal --default-toolchain none
```

> O primeiro comando instala o compilador C. O último é o instalador oficial do Rust, sem a documentação, que você não vai usar: aperte Enter na opção padrão. A versão certa quem escolhe é o Titan. Você não vai escrever Rust neste curso. O Titan escreve por você.

**Tela:** feche o terminal e abra outro.

> Feche o terminal e abra de novo, para ele achar o que acabou de instalar.

## 3. O Titan

**Tela:** baixe o arquivo pelo terminal, na pasta pessoal. Troque `ENDERECO` pelo que está na descrição do vídeo.

<!-- pula -->
```sh
cd ~
curl -LO https://ENDERECO/titan.tar.gz
tar xzf titan.tar.gz
cd titan
./instalar.sh
```

> Ele compila o Titan na sua máquina. Leva alguns minutos, só desta vez. Vou cortar a espera.

> Um aviso importante: não apague nem mude de lugar essa pasta `titan`. Os programas que você compilar usam o que está dentro dela.

**Tela:** o fim da instalação e a conferência.

<!-- pula -->
```sh
which titan titanc
```

> São dois comandos. O `titanc` compila um arquivo sozinho: é o que a gente usa neste módulo. O `titan` cuida de um projeto inteiro: é o do sistema web.

## 4. O editor

<!-- pula -->
```sh
code --install-extension ~/titan/titan-vscode.vsix
```

> No WSL, abra o VS Code pelo terminal, com `code .`, e rode este comando ali dentro. A extensão colore o código, completa os nomes e mostra o erro enquanto você digita.

**Tela:** crie a pasta do curso e abra no editor.

```sh
mkdir -p ~/curso
cd ~/curso
```

<!-- pula -->
```sh
code .
```

## Se der errado

**Tela:** estas três linhas, em texto.

| Apareceu | O que é |
|:--|:--|
| `falta um compilador C` | o `build-essential` não foi instalado |
| `falta o Rust` | o terminal é o de antes da instalação: abra outro |
| `titan: comando não encontrado` | o mesmo: abra outro terminal |

## Tarefa

> Rode `titan` sozinho no terminal e leia a lista de comandos. Você vai reconhecer cada um até o fim do curso.

## Fechamento

> Tudo instalado. Na próxima aula, o primeiro programa.
