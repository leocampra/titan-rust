# Aula 03 · O primeiro programa

**Módulo 1: A linguagem Titan** · 6 min · pasta `~/curso`

**Ao final, o aluno** escreve, compila e roda um programa em Titan, e sabe o que o compilador fez.

## Abertura

> Hoje a gente escreve o primeiro programa e vê o que acontece por trás.

## 1. Escrever

**Tela:** o editor, arquivo novo `ola.titan`.

```sh
cd ~/curso
```

```titan ola.titan
function main(args: {string}): integer
    print("Olá, assistência!")
    return 0
end
```

> `function` abre uma função e `end` fecha. A `main` é por onde o programa começa. Entre parênteses vem o que ela recebe: `args`, uma lista de textos, que são as palavras escritas depois do nome do programa. Depois dos dois-pontos, o que ela devolve: um número inteiro. Zero quer dizer "deu tudo certo".

> Repare que o tipo vem depois do nome. É sempre assim no Titan: nome, dois-pontos, tipo.

## 2. Compilar e rodar

```sh
titanc ola.titan
./ola
```
```saida
Olá, assistência!
```

> O `titanc` leu o arquivo e criou um executável com o mesmo nome. A primeira vez demora um pouco mais. Esse `ola` é um programa de verdade: dá para copiar para outro Linux e rodar, sem instalar nada lá.

## 3. O que ele fez

**Tela:** abra `build/ola/src/main.rs` no editor, só para mostrar.

```sh
ls build/ola/src
```
```saida
main.rs
```

> Olha o que tem na pasta `build`: o seu programa, escrito em Rust. O Titan traduz e o compilador do Rust faz o executável. Você não mexe aqui. É só para saber que não tem mágica.

## 4. Receber algo de fora

**Tela:** mude o arquivo.

```titan ola.titan
function main(args: {string}): integer
    if #args == 0 then
        print("Olá, assistência!")
        return 0
    end
    print("Olá, " .. args[1] .. "!")
    return 0
end
```

> O jogo da velha dá o tamanho da lista. O `args[1]` é o primeiro item. No Titan a contagem começa no um, e não no zero. E os dois pontinhos juntam textos.

```sh
titanc ola.titan
./ola Bia
```
```saida
Olá, Bia!
```

## Erro de propósito

**Tela:** apague o `end` da última linha e compile.

<!-- guarda -->
```diff ola.titan
     print("Olá, " .. args[1] .. "!")
     return 0
-end
```
<!-- falha -->
```sh
titanc ola.titan
```
```saida
Esperava 'end' para fechar o corpo da função.
```
<!-- desfaz -->

> Ele diz o que esperava e em que linha. Acostume-se a ler a mensagem até o fim: ela está em português e quase sempre diz o que fazer. Ponha o `end` de volta.

## Tarefa

> Faça o programa cumprimentar duas pessoas, com `args[1]` e `args[2]`. O que acontece se você passar só um nome?

**Resposta, para você:** com um nome só, ele para com `índice 2 fora da faixa (array tem 1 elementos)`. É a deixa para a aula 5, das condições.

## Fechamento

> Você já compila Titan. Na próxima, os tipos: número, texto e, o mais importante para quem vende, dinheiro.
