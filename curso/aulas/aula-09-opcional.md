# Aula 09 · Quando o valor pode não existir

**Módulo 1: A linguagem Titan** · 7 min · pasta `~/curso`

**Ao final, o aluno** usa o tipo opcional e sabe por que o compilador exige o teste.

## Abertura

> O erro mais famoso da programação é usar um valor que não existe. Nulo, `null`, `undefined`. No Titan, o compilador não deixa.

## 1. O campo opcional

```titan clientes.titan
record Cliente
    nome: string
    email: string?
end

function acha(clientes: {Cliente}, nome: string): Cliente?
    for c in clientes do
        if c.nome == nome then
            return c
        end
    end
    return nil
end

function main(args: {string}): integer
    local clientes: {Cliente} = {
        {nome = "Ana", email = "ana@exemplo.com"},
        {nome = "Caio", email = nil}
    }
    for nome in args do
        local c? = acha(clientes, nome)
        if c ~= nil then
            print("achei " .. c.nome)
        else
            print("não conheço " .. nome)
        end
    end
    return 0
end
```

> A interrogação no tipo quer dizer "pode não ter". O `nil` é o "não tem". A função `acha` devolve `Cliente?`: pode achar ou não, e está escrito na primeira linha dela.

> Ao guardar o resultado, `local c?`, com interrogação. E antes de usar, o teste: se `c` é diferente de `nil`. Dentro do `if`, o Titan sabe que ali tem um cliente.

```sh
titanc clientes.titan
./clientes Ana Zeca
```
```saida
achei Ana
não conheço Zeca
```

## 2. Um campo de cada vez

```diff clientes.titan
             print("achei " .. c.nome)
+            local email? = c.email
+            if email ~= nil then
+                print("  escrever para " .. email)
+            else
+                print("  sem e-mail: ligar")
+            end
         else
```

> Para testar um campo, guarde numa variável antes. É ela que o `if` confere.

```sh
titanc clientes.titan
./clientes Ana Caio
```
```saida
achei Ana
  escrever para ana@exemplo.com
achei Caio
  sem e-mail: ligar
```

## Erro de propósito

**Tela:** tire o teste.

<!-- guarda -->
```diff clientes.titan
         local c? = acha(clientes, nome)
+        print(c.nome)
         if c ~= nil then
```
<!-- falha -->
```sh
titanc clientes.titan
```
```saida
'c' é Cliente? e pode ser nil: teste com `if c ~= nil then` antes de usar como Cliente.
```
<!-- desfaz -->

> Leia comigo: "pode ser nil, teste antes de usar". Ele diz o problema e a solução. Esse erro, em outras linguagens, derruba o sistema na mão do cliente.

> No framework web isso vai virar uma facilidade: a página que não acha o registro devolve `nil`, e o Titan responde "não encontrado" sozinho.

## Tarefa

> Escreva `maior(valores: {integer}): integer?`, que devolve o maior número da lista, ou `nil` se ela estiver vazia.

## Fechamento

> Falta um tipo: o que só pode ser uma de algumas opções. Recebida, em conserto, pronta. Até a próxima!
