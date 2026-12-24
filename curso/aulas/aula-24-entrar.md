# Aula 24 · Entrar no sistema

**Módulo 5: Contas e segurança** · 10 min · pasta `~/curso/assistencia`

**Ao final, o aluno** tem cadastro, entrada, saída e troca de senha, e uma página que só abre para quem entrou.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais; o `titan servir` **parado**.

## Abertura

**Tela:** você, na câmera.

> Login é a parte que mais gente faz errado. Senha guardada do jeito errado, link de recuperação que não vence, robô tentando mil senhas. Neste módulo você não escreve isso do zero. O Titan escreve, no seu projeto, e você lê.

## 1. Gerar as contas

```sh
titan gerar autenticacao
```
```saida
criada: migracoes/0004_contas.toml
criados: src/contas.titan
```

**Tela:** abra `src/contas.titan` e role devagar.

> Cadastrar, entrar, sair, trocar a senha, esqueci a senha e confirmar o e-mail. São umas quinhentas linhas, com comentários, e são suas. As páginas usam a nossa moldura.

**Tela:** `src/app.titan`: as rotas e as tarefas que ele acrescentou.

> E aqui, uma linha nova: `usuario -> contas.atual`. É ela que diz ao Titan como descobrir quem está usando.

## 2. As configurações

```sh
echo "export TITAN_SEGREDO=$(openssl rand -base64 48)" >> ambiente.sh
echo "export TITAN_SMTP_URL=log:" >> ambiente.sh
echo "ambiente.sh" >> .gitignore
source ambiente.sh
```

> O segredo é a chave que protege a sessão de quem entrou. Ele não vai para o GitHub, por isso a linha no `.gitignore`. E o e-mail, enquanto a gente desenvolve, não sai: aparece no terminal.

## 3. Para onde ir depois de entrar

**Tela:** `src/contas.titan`. O código é seu: mude.

```diff src/contas.titan
     if volta ~= nil then
         return web.caminho_local(volta)
     end
-    return "/"
+    return rota("ordens.lista")
 end
@@
     sessao.avisa("Conta criada. Olá, " .. u.nome .. ".")
-    return web.redireciona("/")
+    return web.redireciona(rota("ordens.lista"))
 end
```

> São dois lugares: quem acabou de entrar e quem acabou de se cadastrar. Os dois vão para as ordens.

## 4. A página que exige login

**Tela:** `src/ordens.titan`.

```diff src/ordens.titan
 import clientes
+import contas
 import formata
@@
 componente OrdensLista
     prop ordens: {Ordem}
     prop titulo: string
     prop quantas: integer
     prop total: decimal
+    prop aviso: string?
     visao "ordens_lista.html"
     estilo "ordens.css"
 end
@@
-function lista(em: Situacao?): OrdensLista
+function lista(u: contas.Usuario, em: Situacao?): OrdensLista
     if em ~= nil then
         return {
             ordens = Ordem.onde(situacao == em).ordenar_desc(entrada).com(cliente).limite(100).todos(),
             titulo = descreve(em),
             quantas = Ordem.onde(situacao == em).contar(),
-            total = Ordem.onde(situacao == em).soma(valor)
+            total = Ordem.onde(situacao == em).soma(valor),
+            aviso = nil
         }
     end
     return {
         ordens = Ordem.ordenar_desc(entrada).com(cliente).limite(100).todos(),
         titulo = "Ordens de serviço",
         quantas = Ordem.contar(),
-        total = Ordem.soma(valor)
+        total = Ordem.soma(valor),
+        aviso = sessao.aviso()
     }
 end
```

> Olhe só a primeira linha da função: `u: contas.Usuario`. Pronto. A página agora exige login. Quem não entrou vai para a tela de entrar e, depois, volta para onde queria ir.

> Não tem como esquecer uma conferência no meio do código. Se a função precisa do usuário, só roda com um usuário.

```diff src/ordens_lista.html
   <h1>{titulo}</h1>
+  {#se aviso ~= nil}<p role="status"><strong>{aviso}</strong></p>{/se}
```

```diff src/moldura.html
     <a href={rota("site.sobre")}>Sobre</a>
+    <a href={rota("contas.conta")}>Minha conta</a>
```

## 5. Testar

```sh
titan servir
```

**Tela:** numa janela anônima, abra `/ordens`. Depois cadastre-se.

<!-- abre /ordens 303 /entrar?volta=%2Fordens -->
<!-- envia /cadastrar -> /cadastrar {"nome": "Bia", "email": "bia@loja.exemplo", "senha": "12345678"} 303 /cadastrar -->
<!-- envia /cadastrar -> /cadastrar {"nome": "Bia", "email": "bia@loja.exemplo", "senha": "a loja abre as nove"} 303 /ordens -->
<!-- abre /ordens 200 "Conta criada. Olá, Bia." -->
<!-- abre /conta 200 "bia@loja.exemplo" -->

> Uma senha curta ele não aceita. Pede doze letras, e recusa as que todo mundo usa. Uma frase funciona bem.

**Tela:** o terminal do `titan servir`, com o e-mail de confirmação.

<!-- registro "Confirme o seu e-mail" -->

> E aqui está o e-mail que seria mandado. Copie o endereço, abra, confirme. No módulo 7 ele sai de verdade.

**Tela:** em "Minha conta", saia.

<!-- envia /conta -> /sair {} 303 / -->
<!-- abre /ordens 303 /entrar?volta=%2Fordens -->

## Erro de propósito

**Tela:** no `app.titan`, apague a linha `usuario -> contas.atual` e salve.

<!-- guarda -->
```diff src/app.titan
-    usuario -> contas.atual
```
<!-- falha -->
```sh
titan rotas
```
```saida
usuario ->
```
<!-- desfaz -->

> Tem página pedindo o usuário e ninguém dizendo como achá-lo. Ele não deixa a porta aberta por engano: não compila.

## Tarefa

> Leia a função `entra`, no `contas.titan`, linha por linha. O que acontece na décima senha errada? E por que a mensagem é "e-mail ou senha incorretos", e não "este e-mail não existe"?

**Resposta, para você:** o `limite.tenta` segura as tentativas por alguns minutos. A mensagem é uma só para ninguém descobrir quem tem conta.

## Fechamento

> Entrar, já dá. Mas quem entra vê as ordens de todo mundo. Na próxima aula, cada loja no seu canto.
