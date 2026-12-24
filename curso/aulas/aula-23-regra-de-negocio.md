# Aula 23 · A ordem anda: a regra do negócio

**Módulo 4: Formulários** · 8 min · pasta `~/curso/assistencia`

**Ao final, o aluno** cria uma ação própria, com um botão e uma regra que o sistema não deixa furar.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais e o `titan servir` rodando.

## Abertura

> Recebida, em conserto, pronta, entregue. Ninguém entrega um aparelho que ainda está desmontado. Essa regra é do negócio, e o lugar dela é o código, não a memória de quem atende.

## 1. A regra, sozinha

**Tela:** `src/ordens.titan`.

```diff src/ordens.titan
+-- Para onde a ordem vai. De `Entregue`, para lugar nenhum.
+function proxima(s: Situacao): Situacao?
+    match s with
+        Recebida then
+            return EmConserto
+        EmConserto then
+            return Pronta
+        Pronta then
+            return Entregue
+        Entregue then
+            return nil
+    end
+end
+
+-- O que o botão diz.
+function acao(s: Situacao): string
+    local nome: string = match s with
+        Recebida then "Começar o conserto"
+        EmConserto then "Marcar como pronta"
+        Pronta then "Entregar ao cliente"
+        Entregue then ""
+    end
+    return nome
+end
+
+-- O que impede a ordem de ir para `nova`, ou `nil` se nada impede.
+function impede(ordem: Ordem, nova: Situacao): string?
+    match nova with
+        Pronta then
+            if ordem.valor == 0.00 then
+                return "ponha o valor antes de marcar como pronta"
+            end
+        _ then
+            return nil
+    end
+    return nil
+end
+
 function lista(em: Situacao?): OrdensLista
```

> Três funções que não sabem nada de página. Entra uma situação, sai a próxima. Entra a ordem, sai o motivo de não poder. São fáceis de ler e, no módulo 8, vão ser fáceis de testar.

> Repare que eu pergunto pela situação com `match`, e não com dois sinais de igual. Fora de uma consulta ao banco, enum se confere assim.

## 2. A ação

```diff src/ordens.titan
     sessao.avisa("Ordem " .. ordem.id .. " aberta.")
     return web.redireciona(rota("ordens.mostra", ordem.id))
 end
+
+function avanca(id: integer): web.Resposta?
+    local ordem? = acha(id)
+    if ordem ~= nil then
+        local nova? = proxima(ordem.situacao)
+        if nova ~= nil then
+            local motivo? = impede(ordem, nova)
+            if motivo ~= nil then
+                return web.invalido({["id"] = motivo})
+            end
+            ordem.situacao = nova
+            ordem:salvar()
+            sessao.avisa("Agora está: " .. descreve(nova) .. ".")
+            return web.redireciona(rota("ordens.mostra", id))
+        end
+        return web.invalido({["id"] = "esta ordem já foi entregue"})
+    end
+    return nil
+end
```

> Leia de fora para dentro. Existe a ordem? Existe uma próxima situação? Nada impede? Então muda, grava e avisa. Cada "não" tem a sua resposta.

```diff src/ordens_mostra.html
   <p><span class="situacao">{descreve(ordem.situacao)}</span></p>
+  <form acao={rota("ordens.avanca", ordem.id)}>
+    {@erro id}
+    {#se proxima(ordem.situacao) ~= nil}<button>{acao(ordem.situacao)}</button>{/se}
+  </form>
```

```diff src/app.titan
     recurso "/ordens" -> ordens exceto edita, atualiza, remove
+    post "/ordens/{id}/avancar" -> ordens.avanca
```

> Um botão que muda dados é um formulário, mesmo sem nenhum campo. E a rota é `post`.

## 3. Testar

```sh
titan servir
```
<!-- abre /ordens/5 200 "Começar o conserto" -->
<!-- envia /ordens/5 -> /ordens/5/avancar {} 303 /ordens/5 -->
<!-- abre /ordens/5 200 "Agora está: Em conserto." "Marcar como pronta" -->
<!-- envia /ordens/5 -> /ordens/5/avancar {} 303 /ordens/5 -->
<!-- envia /ordens/5 -> /ordens/5/avancar {} 303 /ordens/5 -->
<!-- abre /ordens/5 200 "Agora está: Entregue." !"<button>" -->

**Tela:** leve uma ordem até o fim, um clique de cada vez.

**Tela:** abra a mesma ordem em duas abas. Entregue na primeira e clique no botão da segunda, que ficou velha.

<!-- envia /ordens/4 -> /ordens/4/avancar {} 303 /ordens/4 -->

> A segunda aba ainda mostrava o botão, mas a regra está no servidor. Ele recusou, e disse por quê.

## Erro de propósito

**Tela:** acrescente `Cancelada` ao enum e salve.

<!-- guarda -->
```diff src/ordens.titan
 enum Situacao
     Recebida
+    Cancelada
     EmConserto
```
<!-- falha -->
```sh
titan rotas
```
```saida
`match` não cobre todas as variantes de 'Situacao': falta(m) Cancelada
```
<!-- desfaz -->

> É a aula 10 num sistema de verdade. Uma situação nova, e ele lista cada lugar que precisa de uma decisão sua.

## Tarefa

> Crie a ação "cancelar", que só vale para uma ordem recebida. O que acontece com o filtro da lista?

## Fechamento

> Você já escreveu dois cadastros à mão. O terceiro o Titan escreve. Até a próxima!
