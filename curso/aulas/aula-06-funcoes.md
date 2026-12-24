# Aula 06 · Funções

**Módulo 1: A linguagem Titan** · 7 min · pasta `~/curso`

**Ao final, o aluno** separa um cálculo numa função com nome, entrada e saída.

## Abertura

> O preço de um conserto é peça mais mão de obra, menos o desconto. Essa conta vai aparecer em dez lugares do sistema. Se ela estiver escrita dez vezes, um dia uma delas vai estar errada.

## 1. Uma função

```titan orcamento.titan
function total(peca: decimal, mao_de_obra: decimal): decimal
    return peca + mao_de_obra
end

function main(args: {string}): integer
    print("tela:    R$ " .. total(350.00, 120.00))
    print("bateria: R$ " .. total(180.00, 60.00))
    return 0
end
```

```sh
titanc orcamento.titan
./orcamento
```
```saida
tela:    R$ 470.00
bateria: R$ 240.00
```

> Entre parênteses, o que entra: cada um com nome e tipo. Depois dos dois-pontos, o que sai. No começo parece muito escrever, mas a primeira linha já diz como usar a função, e o editor mostra isso para você.

## 2. Uma função que usa outra

```diff orcamento.titan
+import decimal
+
 function total(peca: decimal, mao_de_obra: decimal): decimal
     return peca + mao_de_obra
 end
 
+-- Quem paga à vista tem 5% de desconto.
+function a_vista(valor: decimal): decimal
+    return decimal.arredonda(valor - valor * 0.05, 2)
+end
+
 function main(args: {string}): integer
-    print("tela:    R$ " .. total(350.00, 120.00))
-    print("bateria: R$ " .. total(180.00, 60.00))
+    local tela = total(350.00, 120.00)
+    print("tela:    R$ " .. tela)
+    print("à vista: R$ " .. a_vista(tela))
     return 0
 end
```

```sh
titanc orcamento.titan
./orcamento
```
```saida
tela:    R$ 470.00
à vista: R$ 446.50
```

> Porcentagem de dinheiro costuma dar mais de duas casas. O `decimal.arredonda` deixa com duas, que é o que se cobra. E ele vem de um `import`, como o `texto` da aula passada.

> Dois tracinhos começam um comentário. Escreva neles o porquê, e não o que a linha faz.

> Repare que aqui eu não escrevi o tipo da `tela`. A função já diz que devolve `decimal`.

## 3. Função que não devolve nada

```diff orcamento.titan
+local function linha(nome: string, valor: decimal)
+    print(nome .. ": R$ " .. valor)
+end
+
 function main(args: {string}): integer
     local tela = total(350.00, 120.00)
-    print("tela:    R$ " .. tela)
-    print("à vista: R$ " .. a_vista(tela))
+    linha("tela", tela)
+    linha("à vista", a_vista(tela))
     return 0
 end
```

```sh
titanc orcamento.titan
./orcamento
```
```saida
tela: R$ 470.00
à vista: R$ 446.50
```

> Sem os dois-pontos no fim, ela só faz, não devolve. E o `local` na frente quer dizer que só este arquivo enxerga a função. Quando o programa tiver vários arquivos, isso vai importar.

## Erro de propósito

<!-- guarda -->
```diff orcamento.titan
-    local tela = total(350.00, 120.00)
+    local tela = total(350.00)
```
<!-- falha -->
```sh
titanc orcamento.titan
```
```saida
'total' espera 2 argumento(s), mas recebeu 1.
```
<!-- desfaz -->

> Faltou a mão de obra, e o compilador percebeu. Mudou uma função? Ele aponta todos os lugares que ainda chamam do jeito antigo. Num sistema grande, isso vale ouro.

## Tarefa

> Crie a função `parcela`, que recebe o valor e o número de vezes, e devolve quanto fica cada uma.

> Uma dica: a barra não divide `decimal`. Tente, e leia o que o compilador diz.

**Resposta, para você:** o compilador responde "use `decimal.divide(a, b, casas)`, que diz quantas casas o resultado tem". Fica `return decimal.divide(valor, vezes as decimal, 2)`: o `as` converte o inteiro em decimal. R$ 470,00 em três vezes dá R$ 156,67.

## Fechamento

> Na próxima: guardar muitas coisas de uma vez, com listas e mapas.
