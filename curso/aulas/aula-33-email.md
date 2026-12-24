# Aula 33 · "Seu aparelho está pronto": e-mail e tarefas

**Módulo 7: Além da página** · 9 min · pasta `~/curso/assistencia`

**Ao final, o aluno** manda um e-mail em segundo plano, sem travar a página e sem perder o envio.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais, o `titan servir` rodando e a conta da Bia aberta.

## Abertura

> Mandar um e-mail leva dois, três segundos, e às vezes falha. Se isso acontecer dentro do clique, a pessoa espera, clica de novo, e manda dois. Por isso o e-mail sai em segundo plano.

## 1. A carta

**Tela:** `src/ordens.titan`.

```diff src/ordens.titan
 import contas
+import email as correio
 import formata
@@
+-- A tarefa `ordem_pronta`: avisa o cliente, se ele tem e-mail.
+function avisa_pronta(numero: integer)
+    local ordem? = Ordem.onde(id == numero).com(cliente).primeiro()
+    if ordem ~= nil then
+        local para? = ordem.cliente.email
+        if para ~= nil then
+            correio.envia({
+                para = para,
+                assunto = "Seu " .. ordem.aparelho .. " está pronto",
+                texto = "Olá, " .. ordem.cliente.nome .. "!\n\nPode vir buscar. Para acompanhar:\n\n"
+                    .. endereco_do_cliente(ordem.id) .. "\n"
+            })
+        end
+    end
+end
+
 function avanca(u: contas.Usuario, id: integer): web.Resposta?
@@
             ordem.situacao = nova
             ordem:salvar()
+            match nova with
+                Pronta then
+                    tarefa("ordem_pronta", ordem.id)
+                _ then
+            end
             sessao.avisa("Agora está: " .. descreve(nova) .. ".")
```

> O `import email as correio` dá um apelido, porque aqui já tem coluna chamada `email`.

> A `avisa_pronta` recebe só o número, e busca a ordem de novo. Entre o clique e o envio pode passar um minuto, e a carta tem de sair com o que vale na hora.

> E dentro da `avanca`, uma linha: `tarefa("ordem_pronta", ordem.id)`. Ela não manda nada. Ela anota na fila.

```diff src/app.titan
 -- Os e-mails das contas, pela fila.
 tarefas
+    ordem_pronta -> ordens.avisa_pronta
```

> Aqui o nome da tarefa encontra a função.

## 2. Testar

```sh
titan servir
```
<!-- envia /entrar -> /entrar {"email": "bia@loja.exemplo", "senha": "a loja abre as nove"} 303 /ordens -->
<!-- envia /ordens/1 -> /ordens/1/avancar {} 303 /ordens/1 -->
<!-- envia /ordens/1 -> /ordens/1/avancar {} 303 /ordens/1 -->
<!-- abre /ordens/1 200 "Agora está: Pronta." -->
<!-- registro "Seu Celular está pronto" -->

**Tela:** leve a ordem da Ana até "Pronta" e olhe o terminal do servidor.

> A página respondeu na hora. Logo depois, a carta apareceu no terminal, com o endereço dentro.

## 3. E se falhar?

> A fila mora no banco. Se o servidor cair, quando ele voltar a tarefa continua lá. Se o provedor de e-mail estiver fora, o Titan tenta de novo, esperando cada vez mais. E se a ordem não gravar, a tarefa também não existe: as duas entram juntas ou nenhuma entra.

## 4. Mandar de verdade

**Tela:** o `ambiente.sh` no editor. Mostre, com dados de exemplo, e nunca com a senha real.

<!-- pula -->
```sh
export TITAN_SMTP_URL='smtps://usuario:senha@smtp.seuprovedor.com:465'
export TITAN_EMAIL_DE='Assistência da Bia <oi@sualoja.com.br>'
export TITAN_URL='https://sualoja.com.br'
```

> Esses dados quem dá é o seu provedor de e-mail. O `TITAN_URL` é o endereço do site, que começa os links da carta. Só a configuração muda. O código, não.

**Nota para você:** se for gravar o envio real, crie uma senha só para isso no provedor e apague depois do vídeo.

## 5. Todo dia, na mesma hora

**Tela:** mostre, sem rodar.

```titan
tarefas
    todo_dia "08:00" -> ordens.lembra_de_buscar
end
```

> Também dá para rodar uma função todo dia. O fuso é o da variável `TITAN_FUSO`.

## Erro de propósito

**Tela:** troque o nome da tarefa na chamada.

<!-- guarda -->
```diff src/ordens.titan
-                    tarefa("ordem_pronta", ordem.id)
+                    tarefa("ordem_ficou_pronta", ordem.id)
```
<!-- falha -->
```sh
titan rotas
```
```saida
ordem_ficou_pronta
```
<!-- desfaz -->

> Nome de tarefa em texto solto é receita de defeito escondido. Aqui ele confere.

## Tarefa

> Escreva a `lembra_de_buscar`: um e-mail para cada ordem pronta há mais de cinco dias. O que falta no modelo para saber desde quando ela está pronta?

## Fechamento

> Na próxima, a gente abre uma porta para outros programas: a API.
