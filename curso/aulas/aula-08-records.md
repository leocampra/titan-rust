# Aula 08 · Records: juntar o que anda junto

**Módulo 1: A linguagem Titan** · 8 min · pasta `~/curso`

**Ao final, o aluno** cria um tipo próprio, com campos e métodos.

## Abertura

> Uma ordem de serviço tem o aparelho, o defeito e o valor. Você poderia usar três variáveis. Mas e com cinquenta ordens? No Titan você cria o seu próprio tipo.

## 1. O record

```titan ordens.titan
record Ordem
    aparelho: string
    defeito: string
    valor: decimal
end

function main(args: {string}): integer
    local ordem: Ordem = {aparelho = "Celular", defeito = "tela quebrada", valor = 470.00}
    print(ordem.aparelho .. ": " .. ordem.defeito)

    ordem.valor = 450.00
    print("novo valor: R$ " .. ordem.valor)
    return 0
end
```

> `record` cria um tipo com campos. Para fazer uma ordem, chaves e o nome de cada campo. Para ler ou mudar, ponto.

```sh
titanc ordens.titan
./ordens
```
```saida
Celular: tela quebrada
novo valor: R$ 450.00
```

## 2. Uma lista de records

```titan ordens.titan
record Ordem
    aparelho: string
    defeito: string
    valor: decimal
end

function Ordem:resumo(): string
    return self.aparelho .. " (" .. self.defeito .. "): R$ " .. self.valor
end

function soma(ordens: {Ordem}): decimal
    local total: decimal = 0.00
    for o in ordens do
        total = total + o.valor
    end
    return total
end

function main(args: {string}): integer
    local ordens: {Ordem} = {
        {aparelho = "Celular", defeito = "tela quebrada", valor = 470.00},
        {aparelho = "Notebook", defeito = "não liga", valor = 320.00}
    }
    for o in ordens do
        print(o:resumo())
    end
    print("total: R$ " .. soma(ordens))
    return 0
end
```

> A função `Ordem:resumo`, com dois-pontos no nome, é um método: ela pertence à ordem, e o `self` é a ordem em que ela foi chamada.

> E a `soma` recebe uma lista de ordens. Guarde este desenho, record mais lista mais laço: é metade de qualquer sistema.

```sh
titanc ordens.titan
./ordens
```
```saida
Celular (tela quebrada): R$ 470.00
Notebook (não liga): R$ 320.00
total: R$ 790.00
```

## Erro de propósito

<!-- guarda -->
```diff ordens.titan
-        {aparelho = "Notebook", defeito = "não liga", valor = 320.00}
+        {aparelho = "Notebook", defeito = "não liga"}
```
<!-- falha -->
```sh
titanc ordens.titan
```
```saida
falta o campo 'valor' no construtor de 'Ordem'
```
<!-- desfaz -->

> Esqueci o valor, e ele me disse qual campo faltou. Imagine criar um campo novo num sistema de vinte telas: o compilador mostra as vinte.

## Tarefa

> Crie o record `Cliente`, com nome e telefone, e um método que devolva "Ana, telefone tal".

## Fechamento

> Mas e o e-mail? Tem cliente que não tem. Na próxima aula: o valor que pode não existir.
