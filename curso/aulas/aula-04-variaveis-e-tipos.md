# Aula 04 · Variáveis, números e dinheiro

**Módulo 1: A linguagem Titan** · 8 min · pasta `~/curso`

**Ao final, o aluno** declara variáveis e sabe por que dinheiro usa `decimal`.

## Abertura

> Todo sistema guarda texto, número e dinheiro. Hoje você vê como o Titan trata cada um, e um erro com dinheiro que muita linguagem deixa passar.

## 1. Os tipos do dia a dia

```titan tipos.titan
function main(args: {string}): integer
    local loja: string = "Assistência da Bia"
    local aparelhos: integer = 12
    local nota: float = 4.8
    local aberta: boolean = true

    print(loja .. " tem " .. aparelhos .. " aparelhos na bancada.")
    print("Nota dos clientes: " .. nota)
    if aberta then
        print("Aberta agora.")
    end
    return 0
end
```

> `local` cria uma variável. `string` é texto, `integer` é número inteiro, `float` é número com casas, e `boolean` é verdadeiro ou falso.

```sh
titanc tipos.titan
./tipos
```
```saida
Assistência da Bia tem 12 aparelhos na bancada.
Nota dos clientes: 4.8
Aberta agora.
```

> Se o valor já diz o tipo, você pode não escrever.

**Tela:** troque a primeira linha por esta e compile de novo.

```diff tipos.titan
-    local loja: string = "Assistência da Bia"
+    local loja = "Assistência da Bia"
```

```sh
titanc tipos.titan
./tipos
```
```saida
Assistência da Bia tem 12
```

## 2. As contas

```titan contas.titan
function main(args: {string}): integer
    local aparelhos = 12
    local tecnicos = 5
    print("dividido:      " .. aparelhos / tecnicos)
    print("para cada um:  " .. aparelhos // tecnicos)
    print("sobram:        " .. aparelhos % tecnicos)
    return 0
end
```

```sh
titanc contas.titan
./contas
```
```saida
dividido:      2.4
para cada um:  2
sobram:        2
```

> Uma barra divide com as casas. Duas barras dão o inteiro. O sinal de porcentagem é o resto.

## 3. Dinheiro é decimal

**Tela:** acrescente antes do `return 0` e rode.

```diff contas.titan
     print("sobram:        " .. aparelhos % tecnicos)
+
+    print("com float:     " .. 0.1 + 0.2)
+    local taxa: decimal = 0.1
+    local frete: decimal = 0.2
+    print("com decimal:   " .. taxa + frete)
     return 0
```

```sh
titanc contas.titan
./contas
```
```saida
com float:     0.30000000000000004
com decimal:   0.3
```

> Olha o primeiro: zero vírgula um mais zero vírgula dois deu zero vírgula três e um lixinho no fim. Isso não é defeito do Titan: acontece em quase toda linguagem, porque o `float` guarda o número em binário. Num relatório com mil vendas, esse lixinho vira centavo faltando.

> O `decimal` guarda o número como a gente escreve. Regra do curso: dinheiro é sempre `decimal`.

> Atenção a um detalhe: `local preco = 189.90`, sem o tipo, é `float`. Para dinheiro, escreva o tipo.

## Erro de propósito

<!-- guarda -->
```diff tipos.titan
-    local aparelhos: integer = 12
+    local aparelhos: integer = "doze"
```
<!-- falha -->
```sh
titanc tipos.titan
```
```saida
esperado integer, encontrado string
```
<!-- desfaz -->

> "Esperado integer, encontrado string", com a linha e a coluna. O programa nem chega a existir. Em muita linguagem, esse erro só apareceria com o cliente usando.

## Tarefa

> Faça um programa com o preço de uma peça e o da mão de obra, em `decimal`, que mostre o total e o total com dez por cento de desconto.

**Resposta, para você:** `local total: decimal = peca + mao` e `total - total * 0.10`.

## Fechamento

> Texto, número e dinheiro resolvidos. Na próxima, o programa começa a decidir e a repetir.
