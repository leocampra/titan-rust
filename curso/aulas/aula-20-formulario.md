# Aula 20 · O primeiro formulário

**Módulo 4: Formulários** · 10 min · pasta `~/curso/assistencia`

**Ao final, o aluno** cadastra um cliente pelo navegador, com os erros aparecendo embaixo de cada campo.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais e o `titan servir` rodando.

## Abertura

**Tela:** você, na câmera.

> Formulário parece fácil até você listar o que precisa: conferir no navegador, conferir de novo no servidor, mostrar o erro no lugar certo, não perder o que a pessoa digitou, não gravar duas vezes. Hoje você escreve só os campos.

## 1. O que o formulário manda

**Tela:** `src/clientes.titan`.

```diff src/clientes.titan
 -- Os clientes da loja.
 import moldura
+import sessao
+import web
 
 modelo Cliente
     nome: string      tamanho 2..80
     telefone: string  tamanho 8..20, unico
     email: string?    formato email
 end
 
+-- O que chega do formulário.
+record DadosDeCliente
+    nome: string      tamanho 2..80
+    telefone: string  tamanho 8..20
+    email: string?    formato email
+end
+
 componente ClientesLista
     prop clientes: {Cliente}
     prop busca: string
+    prop aviso: string?
     visao "clientes_lista.html"
 end
+
+componente ClientesNovo
+    visao "clientes_novo.html"
+    estilo "formulario.css"
+end
```

> Por que não usar o modelo direto? Porque o modelo é a tabela, e o formulário é o que eu aceito de fora. Se amanhã o cliente tiver um campo "desconto", ninguém consegue se dar desconto mandando esse campo escondido. Ele não está na lista.

## 2. As duas funções

```diff src/clientes.titan
 function lista(busca: string?): ClientesLista
     if busca ~= nil then
         return {
             clientes = Cliente.onde(nome.procura(busca) or telefone.contem(busca)).ordenar(nome).limite(50).todos(),
-            busca = busca
+            busca = busca,
+            aviso = nil
         }
     end
-    return {clientes = Cliente.ordenar(nome).limite(50).todos(), busca = ""}
+    return {clientes = Cliente.ordenar(nome).limite(50).todos(), busca = "", aviso = sessao.aviso()}
 end
+
+function novo(): ClientesNovo
+    return {}
+end
+
+function cria(d: DadosDeCliente): web.Resposta
+    local cliente = Cliente.criar(d)
+    sessao.avisa(cliente.nome .. " foi cadastrado.")
+    return web.redireciona(rota("clientes.lista"))
+end
```

> A `novo` mostra o formulário vazio. A `cria` recebe os dados. Quando ela começa a rodar, as regras já foram conferidas: se o nome veio vazio, ela nem é chamada.

> Depois de gravar, ela não devolve uma página: redireciona. Assim, se a pessoa atualizar o navegador, não cadastra de novo. E o `sessao.avisa` deixa um recado que aparece uma vez só, na página seguinte.

## 3. O HTML

```html src/clientes_novo.html
<moldura.Moldura titulo="Novo cliente">
  <h1>Novo cliente</h1>
  <form class="ficha" acao={rota("clientes.cria")}>
    <label for="nome">Nome</label>
    <input id="nome" name="nome" autocomplete="off">
    <label for="telefone">Telefone</label>
    <input id="telefone" name="telefone" type="tel">
    <label for="email">E-mail, se tiver</label>
    <input id="email" name="email">
    <button>Cadastrar</button>
  </form>
</moldura.Moldura>
```

```css src/formulario.css
.ficha { display: grid; gap: 0.4rem; max-width: 28rem; }
.ficha label { font-weight: 600; margin-top: 0.5rem; }
.ficha input, .ficha select, .ficha textarea { padding: 0.5rem; font: inherit; border: 1px solid #8a8a93; border-radius: 0.4rem; }
.ficha [aria-invalid="true"] { border-color: #b3261e; }
.ficha button { justify-self: start; margin-top: 0.8rem; padding: 0.6rem 1.2rem; font: inherit; color: #fff; background: #14532d; border: 0; border-radius: 0.4rem; cursor: pointer; }
```

> Repare em `acao`, sem o til e sem o cê-cedilha, no lugar do `action`. É ela que liga o formulário à função. O Titan olha o que a função recebe e completa o resto. Já vamos ver.

```diff src/clientes_lista.html
   <h1>Clientes</h1>
+  {#se aviso ~= nil}<p role="status"><strong>{aviso}</strong></p>{/se}
+  <p><a href={rota("clientes.novo")}>Novo cliente</a></p>
```

```diff src/app.titan
     get "/clientes" -> clientes.lista
+    get "/clientes/novo" -> clientes.novo
+    post "/clientes" -> clientes.cria
```

> `get` mostra, `post` grava. Um link nunca grava nada.

## 4. Testar

```sh
titan servir
```

**Tela:** `/clientes/novo`. Envie vazio; depois com o telefone curto; depois certo.

<!-- envia /clientes/novo -> /clientes {"nome": "", "telefone": "123", "email": "nada"} 303 /clientes/novo -->
<!-- abre /clientes/novo 200 "deve ter entre 2 e 80 caracteres" "deve ter entre 8 e 20 caracteres" "value=\"123\"" -->
<!-- envia /clientes/novo -> /clientes {"nome": "Davi Reis", "telefone": "11 95555-4444", "email": ""} 303 /clientes -->
<!-- abre /clientes 200 "Davi Reis foi cadastrado." -->
<!-- abre /clientes 200 !"foi cadastrado" -->

> Os três erros de uma vez, cada um no seu campo, e o que eu digitei continua lá.

**Tela:** `Ctrl+U` na página do formulário.

> Olhe o que ele escreveu por mim: `required`, `maxlength`, o tipo do campo. Saiu tudo do record. E este campo escondido, `_csrf`, é uma proteção que a gente vê no módulo 5.

**Tela:** cadastre outro cliente com o mesmo telefone.

<!-- envia /clientes/novo -> /clientes {"nome": "Outro", "telefone": "11 95555-4444", "email": ""} 303 /clientes/novo -->
<!-- abre /clientes/novo 200 "já existe" -->

> Esse erro só o banco sabe, e ele também aparece embaixo do campo.

## Erro de propósito

<!-- guarda -->
```diff src/clientes_novo.html
-    <input id="telefone" name="telefone" type="tel">
+    <input id="telefone" name="fone" type="tel">
```
<!-- falha -->
```sh
titan rotas
```
```saida
fone
```
<!-- desfaz -->

> O campo se chama `telefone` no record e `fone` no HTML. Em outro lugar isso chegaria vazio, e você ia procurar por meia hora. Aqui não compila.

## Tarefa

> Acrescente uma regra: o telefone só pode ter números, espaço e traço. Dica: `formato "regex"`.

## Fechamento

> Cadastrar já dá. Na próxima, corrigir e apagar.
