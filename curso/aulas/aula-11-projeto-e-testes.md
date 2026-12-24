# Aula 11 · Vários arquivos, regras e o primeiro teste

**Módulo 1: A linguagem Titan** · 10 min · pasta `~/curso`

**Ao final, o aluno** monta um projeto com `titan.toml`, valida dados com regras e escreve um teste.

## Abertura

> Até aqui, cada programa foi um arquivo. Um sistema tem dezenas. Hoje a gente organiza em módulos e vê duas coisas que voltam no curso inteiro: regra no campo e teste.

## 1. O projeto

```sh
mkdir -p orcamentos/src orcamentos/testes
cd orcamentos
```

```toml titan.toml
[pacote]
nome = "orcamentos"
principal = "src/principal.titan"

[modulos]
precos = "src/precos.titan"
```

> O `titan.toml` é a ficha do projeto: o nome, por onde começa e quais são os módulos. Módulo é um arquivo com um apelido.

## 2. O módulo, com regras

```titan src/precos.titan
record Item
    nome: string    tamanho 1..40
    valor: decimal  minimo 0.01
end

function total(itens: {Item}): decimal
    local soma: decimal = 0.00
    for i in itens do
        soma = soma + i.valor
    end
    return soma
end
```

> Olha o que vem depois do tipo: `tamanho` de um a quarenta, `minimo` zero vírgula zero um. São as regras do campo. Você escreve uma vez, junto do dado.

## 3. O principal

```titan src/principal.titan
import json
import precos

function main(args: {string}): integer
    local itens: {precos.Item} = {
        {nome = "tela", valor = 350.00},
        {nome = "mão de obra", valor = 120.00}
    }
    print("total: R$ " .. precos.total(itens))
    print(json.codifica(itens))

    local ruim: precos.Item = {nome = "", valor = 0.00}
    for campo, erro in ruim.validar() do
        print(campo .. ": " .. erro)
    end
    return 0
end
```

> `import precos` traz o seu módulo, e `precos.total` usa a função dele. O `json.codifica` transforma qualquer dado em JSON. E o `validar` confere as regras e devolve um mapa: o campo e o que está errado.

```sh
titan construir
./orcamentos
```
```saida
total: R$ 470.00
[{"nome":"tela","valor":"350.00"},{"nome":"mão de obra","valor":"120.00"}]
```

> Agora o comando é o `titan construir`, porque é um projeto, e não um arquivo só.

> Guarde essas mensagens de erro: "deve ter entre 1 e 40 caracteres". No sistema web, elas aparecem embaixo do campo do formulário, sem você escrever mais nada.

## 4. O primeiro teste

```titan testes/precos.titan
import precos
import teste

function teste_soma_os_itens()
    local itens: {precos.Item} = {
        {nome = "tela", valor = 350.00},
        {nome = "cabo", valor = 20.50}
    }
    teste.igual(precos.total(itens), 370.50)
end

function teste_recusa_o_que_nao_tem_nome()
    local item: precos.Item = {nome = "", valor = 10.00}
    teste.igual(#item.validar(), 1)
end
```

> Um arquivo na pasta `testes`. Cada função que começa com `teste` é um teste. O `teste.igual` compara o que saiu com o que devia sair.

```sh
titan testar
```
```saida
ok      precos.soma_os_itens
...
2 testes passaram
```

> Os testes rodam ao mesmo tempo, então a ordem na sua tela pode mudar.

## Erro de propósito

**Tela:** estrague a conta e rode os testes.

<!-- guarda -->
```diff src/precos.titan
-        soma = soma + i.valor
+        soma = i.valor
```
<!-- falha -->
```sh
titan testar
```
```saida
FALHOU...precos.soma_os_itens
```
<!-- desfaz -->

> O programa compila, porque os tipos estão certos. A conta é que está errada, e isso só o teste pega. Ele mostra o arquivo, a linha, o que veio e o que se esperava. Desfaça a mudança.

## Tarefa

> Escreva um teste para uma lista vazia: o total tem de ser zero.

**Resposta, para você:** `teste.igual(precos.total({}), 0.00)`.

## Fechamento

> Fim do primeiro módulo! Você já lê e escreve Titan. Na próxima aula nasce o nosso site.

```sh
cd ..
```
