# Aula 05 · Decidir e repetir

**Módulo 1: A linguagem Titan** · 8 min · pasta `~/curso`

**Ao final, o aluno** usa `if`, `for` e `while`.

## Abertura

> Um aparelho parado há nove dias está atrasado? O programa precisa decidir. E precisa fazer isso para a fila inteira. Hoje: condição e repetição.

## 1. Decidir

```titan prazo.titan
import texto

function main(args: {string}): integer
    if #args == 0 then
        print("uso: ./prazo <dias na bancada>")
        return 1
    end
    local dias = texto.para_inteiro(args[1])
    if dias > 30 then
        print("abandonado")
    elseif dias > 7 then
        print("atrasado")
    else
        print("no prazo")
    end
    return 0
end
```

> Na primeira linha tem uma novidade: `import texto`. O Titan traz conjuntos de funções prontas, e você importa só o que usa. O `texto.para_inteiro` transforma o texto que veio do terminal em número.

> `if`, `then`, `elseif`, `else`, `end`. A condição tem de ser verdadeiro ou falso de verdade. Não existe "número diferente de zero vale como verdadeiro".

```sh
titanc prazo.titan
./prazo 3
./prazo 9
./prazo 45
```
```saida
no prazo
atrasado
abandonado
```

> Para juntar condições, `and` e `or`. Para negar, `not`. Igual é com dois sinais de igual, e diferente é til e igual.

**Tela:** mostre, sem rodar.

```titan
if dias > 7 and dias <= 30 then
if situacao ~= "pronta" then
```

## 2. Repetir um número de vezes

```titan parcelas.titan
function main(args: {string}): integer
    for i = 1, 3 do
        print("parcela " .. i)
    end
    for i = 10, 0, -5 do
        print("faltam " .. i .. " minutos")
    end
    return 0
end
```

```sh
titanc parcelas.titan
./parcelas
```
```saida
parcela 1
parcela 2
parcela 3
faltam 10 minutos
faltam 5 minutos
faltam 0 minutos
```

> De um até três, incluindo o três. O terceiro número é o passo, que pode ser negativo.

## 3. Repetir para cada item

```titan fila.titan
function main(args: {string}): integer
    local fila: {string} = {"Celular", "Notebook", "Tablet"}
    for aparelho in fila do
        if aparelho == "Notebook" then
            continue
        end
        print("consertar: " .. aparelho)
    end
    return 0
end
```

```sh
titanc fila.titan
./fila
```
```saida
consertar: Celular
consertar: Tablet
```

> Este é o que você mais vai usar: para cada aparelho na fila. O `continue` pula para o próximo, e o `break` sai do laço.

## 4. Repetir enquanto

**Tela:** mostre no editor, sem rodar.

```titan
while tentativas < 3 do
    tentativas = tentativas + 1
end
```

> O `while` repete enquanto a condição valer. Use quando você não sabe de antemão quantas vezes vai ser.

## Erro de propósito

<!-- falha -->
```sh
./prazo nove
```
```saida
'nove' não é um inteiro válido
```

> Este é diferente do da aula passada: o programa compilou, porque o texto só chega na hora de rodar. Ele para com uma mensagem clara, em vez de seguir com um número errado. Guarde essa diferença: erro de compilação e erro de execução.

## Tarefa

> Mostre a tabuada do sete, uma linha para cada conta, de um a dez.

**Resposta, para você:** `for i = 1, 10 do print("7 x " .. i .. " = " .. 7 * i) end`.

## Fechamento

> Na próxima aula a gente junta esses pedaços em funções, para não repetir código.
