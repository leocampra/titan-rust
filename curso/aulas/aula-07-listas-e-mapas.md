# Aula 07 · Listas e mapas

**Módulo 1: A linguagem Titan** · 8 min · pasta `~/curso`

**Ao final, o aluno** guarda vários valores numa lista e procura por nome num mapa.

## Abertura

> A fila de aparelhos é uma lista. A tabela de preços é um mapa: você procura pelo nome da peça. São as duas formas de guardar muitos valores, e você vai usar todo dia.

## 1. A lista

```titan listas.titan
function main(args: {string}): integer
    local fila: {string} = {"Celular", "Notebook"}
    fila[#fila + 1] = "Tablet"

    print("primeiro: " .. fila[1])
    print("quantos: " .. #fila)
    for i = 1, #fila do
        print(i .. ". " .. fila[i])
    end
    return 0
end
```

> O tipo é o do item, entre chaves: lista de texto. Para pôr no fim, escreva na posição seguinte: o tamanho mais um.

```sh
titanc listas.titan
./listas
```
```saida
primeiro: Celular
quantos: 3
1. Celular
2. Notebook
3. Tablet
```

## 2. Copiar é copiar mesmo

```diff listas.titan
     print("quantos: " .. #fila)
+
+    local copia = fila
+    copia[1] = "Relógio"
+    print("na fila continua: " .. fila[1])
+
     for i = 1, #fila do
```

```sh
titanc listas.titan
./listas
```
```saida
na fila continua: Celular
```

> Se você vem de JavaScript, Python ou PHP com objetos, repare: mudar a cópia não mudou a original. No Titan, `copia = fila` copia tudo. Menos surpresa.

## 3. O mapa

```titan precos.titan
function main(args: {string}): integer
    local precos: {string: decimal} = {
        ["tela"] = 350.00,
        ["bateria"] = 180.00
    }
    precos["conector"] = 90.00

    print("tela: R$ " .. precos["tela"])
    local soma: decimal = 0.00
    for peca, valor in precos do
        soma = soma + valor
    end
    print("uma de cada: R$ " .. soma)
    return 0
end
```

> O tipo diz a chave e o valor: texto para decimal. Você lê e grava pelo nome, entre colchetes. O laço dá os dois, a peça e o valor.

```sh
titanc precos.titan
./precos
```
```saida
tela: R$ 350.00
uma de cada: R$ 620.00
```

> Uma coisa para guardar: o mapa não tem ordem. Se a ordem importa, use uma lista.

## Erro de propósito

**Tela:** peça uma peça que não existe.

<!-- guarda -->
```diff precos.titan
-    print("tela: R$ " .. precos["tela"])
+    print("câmera: R$ " .. precos["camera"])
```
<!-- falha -->
```sh
titanc precos.titan
./precos
```
```saida
chave não encontrada no map
```
<!-- desfaz -->

> A chave não existe, e o programa para. Ele não inventa um valor vazio. Mais para a frente a gente vê como dizer "pode ser que não exista", sem parar.

## Tarefa

> Faça uma lista com cinco valores em `decimal` e mostre a soma e a média.

**Resposta, para você:** some no laço; a média é `decimal.divide(soma, #valores as decimal, 2)`, com `import decimal` no começo.

## Fechamento

> Lista guarda valores soltos. Mas um cliente tem nome, telefone e e-mail, tudo junto. É o assunto da próxima aula.
