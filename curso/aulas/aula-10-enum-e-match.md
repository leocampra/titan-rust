# Aula 10 · Uma opção entre algumas: enum e match

**Módulo 1: A linguagem Titan** · 7 min · pasta `~/curso`

**Ao final, o aluno** representa situações com `enum` e trata todas com `match`.

## Abertura

> A situação de uma ordem é recebida, em conserto ou pronta. Se você guardar isso num texto, um dia alguém escreve "Pronto", com o, e o relatório não acha. O `enum` resolve.

## 1. O enum

```titan situacao.titan
enum Situacao
    Recebida
    EmConserto(string)
    Pronta(decimal)
end

function descreve(s: Situacao): string
    local frase: string = match s with
        Recebida then "na fila"
        EmConserto(tecnico) then "na mesa de " .. tecnico
        Pronta(valor) then "pronta, R$ " .. valor
    end
    return frase
end

function main(args: {string}): integer
    local todas: {Situacao} = {Recebida, EmConserto("Bia"), Pronta(470.00)}
    for s in todas do
        print(descreve(s))
    end
    return 0
end
```

> O `enum` diz quais são as opções, e mais nenhuma. E uma opção pode levar um valor junto: em conserto leva o nome do técnico, e pronta leva o preço.

> O `match` olha qual é a opção e pega o valor que veio dentro. Aqui ele devolve um texto para cada caso.

```sh
titanc situacao.titan
./situacao
```
```saida
na fila
na mesa de Bia
pronta, R$ 470.00
```

## 2. Quando uma opção nova aparece

**Tela:** acrescente a opção `Entregue` e compile, sem mexer no `match`.

<!-- guarda -->
```diff situacao.titan
     Pronta(decimal)
+    Entregue
 end
```
<!-- falha -->
```sh
titanc situacao.titan
```
```saida
`match` não cobre todas as variantes de 'Situacao': falta(m) Entregue
```

> O dono da loja pediu mais uma situação. O compilador mostra cada lugar do sistema que ainda não sabe o que fazer com ela. Agora sim eu completo.

<!-- desfaz -->
```diff situacao.titan
     Pronta(decimal)
+    Entregue
 end
@@
         Pronta(valor) then "pronta, R$ " .. valor
+        Entregue then "o cliente já levou"
     end
@@
-    local todas: {Situacao} = {Recebida, EmConserto("Bia"), Pronta(470.00)}
+    local todas: {Situacao} = {Recebida, EmConserto("Bia"), Pronta(470.00), Entregue}
```

```sh
titanc situacao.titan
./situacao
```
```saida
pronta, R$ 470.00
o cliente já levou
```

> E se você só se importa com um caso? Use o sublinhado, que vale por "qualquer outro".

**Tela:** mostre, sem rodar.

```titan
match s with
    Pronta(valor) then
        print("cobrar R$ " .. valor)
    _ then
        print("ainda não")
end
```

## Tarefa

> Crie o enum `Pagamento`, com `Dinheiro`, `Pix` e `Cartao(integer)`, em que o número são as parcelas. Escreva uma função que descreva cada um.

## Fechamento

> Você já conhece os tipos do Titan. Na última aula deste módulo, a gente divide o programa em arquivos, valida dados e escreve o primeiro teste.
