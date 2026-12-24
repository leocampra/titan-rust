# Aula 21 · Editar e excluir

**Módulo 4: Formulários** · 9 min · pasta `~/curso/assistencia`

**Ao final, o aluno** tem o cadastro completo, com as sete ações numa linha de rota.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais e o `titan servir` rodando.

## Abertura

> Todo cadastro tem as mesmas ações: listar, ver o formulário, criar, mostrar, ver o formulário de edição, alterar e excluir. São sete. Hoje a gente completa e vê o atalho que o Titan dá.

## 1. As páginas que faltam

**Tela:** `src/clientes.titan`.

```diff src/clientes.titan
 componente ClientesNovo
     visao "clientes_novo.html"
     estilo "formulario.css"
 end
+
+componente ClientesMostra
+    prop cliente: Cliente
+    prop aviso: string?
+    visao "clientes_mostra.html"
+    estilo "formulario.css"
+end
+
+componente ClientesEdita
+    prop cliente: Cliente
+    visao "clientes_edita.html"
+    estilo "formulario.css"
+end
@@
 function cria(d: DadosDeCliente): web.Resposta
     local cliente = Cliente.criar(d)
     sessao.avisa(cliente.nome .. " foi cadastrado.")
-    return web.redireciona(rota("clientes.lista"))
+    return web.redireciona(rota("clientes.mostra", cliente.id))
 end
+
+function mostra(id: integer): ClientesMostra?
+    local cliente? = Cliente.buscar(id)
+    if cliente ~= nil then
+        return {cliente = cliente, aviso = sessao.aviso()}
+    end
+    return nil
+end
+
+function edita(id: integer): ClientesEdita?
+    local cliente? = Cliente.buscar(id)
+    if cliente ~= nil then
+        return {cliente = cliente}
+    end
+    return nil
+end
+
+function atualiza(id: integer, d: DadosDeCliente): web.Resposta?
+    local cliente? = Cliente.buscar(id)
+    if cliente ~= nil then
+        cliente.nome = d.nome
+        cliente.telefone = d.telefone
+        cliente.email = d.email
+        cliente:salvar()
+        sessao.avisa("Alterações gravadas.")
+        return web.redireciona(rota("clientes.mostra", id))
+    end
+    return nil
+end
+
+function remove(id: integer): web.Resposta?
+    local cliente? = Cliente.buscar(id)
+    if cliente ~= nil then
+        cliente:excluir()
+        sessao.avisa(cliente.nome .. " foi excluído.")
+        return web.redireciona(rota("clientes.lista"))
+    end
+    return nil
+end
```

> As quatro começam igual: busca o cliente e, se não achou, `nil`, que vira 404. Para alterar, eu mudo os campos e chamo `salvar`. Para apagar, `excluir`.

```html src/clientes_mostra.html
<moldura.Moldura titulo={cliente.nome}>
  <p><a href={rota("clientes.lista")}>Todos os clientes</a></p>
  <h1>{cliente.nome}</h1>
  {#se aviso ~= nil}<p role="status"><strong>{aviso}</strong></p>{/se}
  <p>{cliente.telefone}{#se cliente.email ~= nil} · {cliente.email}{/se}</p>
  <p><a href={rota("clientes.edita", cliente.id)}>Editar</a></p>
  <details>
    <summary>Excluir</summary>
    <form class="ficha" acao={rota("clientes.remove", cliente.id)}>
      <p>Não há como desfazer.</p>
      {@erro id}
      <button>Excluir de vez</button>
    </form>
  </details>
</moldura.Moldura>
```

```html src/clientes_edita.html
<moldura.Moldura titulo={"Editar " .. cliente.nome}>
  <h1>Editar cliente</h1>
  <form class="ficha" acao={rota("clientes.atualiza", cliente.id)}>
    <label for="nome">Nome</label>
    <input id="nome" name="nome" value={cliente.nome}>
    <label for="telefone">Telefone</label>
    <input id="telefone" name="telefone" type="tel" value={cliente.telefone}>
    <label for="email">E-mail, se tiver</label>
    <input id="email" name="email" value={cliente.email}>
    <button>Gravar</button>
  </form>
</moldura.Moldura>
```

> O `{@erro id}` é o lugar de um erro que não é de nenhum campo. Já já a gente provoca um.

```diff src/clientes_lista.html
-      <li>{c.nome} · {c.telefone}{#se c.email ~= nil} · {c.email}{/se}</li>
+      <li><a href={rota("clientes.mostra", c.id)}>{c.nome}</a> · {c.telefone}{#se c.email ~= nil} · {c.email}{/se}</li>
```

## 2. Sete rotas numa linha

```diff src/app.titan
-    get "/clientes" -> clientes.lista
-    get "/clientes/novo" -> clientes.novo
-    post "/clientes" -> clientes.cria
+    recurso "/clientes" -> clientes
```

```sh
titan rotas
```
```saida
GET     /clientes              clientes.lista
GET     /clientes/novo         clientes.novo
POST    /clientes              clientes.cria  [escreve]
GET     /clientes/{id}         clientes.mostra
GET     /clientes/{id}/editar  clientes.edita
PUT     /clientes/{id}         clientes.atualiza  [escreve]
DELETE  /clientes/{id}         clientes.remove  [escreve]
```

> `recurso` cria as sete rotas, uma para cada função com aqueles nomes: `lista`, `novo`, `cria`, `mostra`, `edita`, `atualiza` e `remove`. Falta alguma num cadastro seu? Você diz qual, com `exceto`: a gente usa isso na próxima aula. E olhe o `[escreve]`: o Titan sabe quais mexem no banco.

## 3. Testar

```sh
titan servir
```
<!-- captura davi /clientes?busca=davi href="/clientes/(\d+)" -->
<!-- envia /clientes/{davi}/editar -> /clientes/{davi} {"nome": "Davi Reis Filho", "telefone": "11 95555-4444", "email": "davi@exemplo.com"} 303 /clientes/{davi} -->
<!-- abre /clientes/{davi} 200 "Davi Reis Filho" "Alterações gravadas." -->
<!-- envia /clientes/{davi} -> /clientes/{davi} {} 303 /clientes -->
<!-- abre /clientes/{davi} 404 -->

**Tela:** edite um cliente e exclua o que você cadastrou na aula passada.

**Tela:** agora tente excluir a Ana, que tem ordens.

<!-- captura ana /clientes?busca=ana href="/clientes/(\d+)" -->
<!-- envia /clientes/{ana} -> /clientes/{ana} {} 303 /clientes/{ana} -->
<!-- abre /clientes/{ana} 200 "Ana Souza" "outros registros" -->

> Não deixou. A Ana tem ordens de serviço, e apagá-la deixaria ordens de ninguém. O banco recusou, e a mensagem apareceu naquele lugar que eu reservei. Eu não escrevi essa conferência: ela veio da relação que a gente declarou.

## Erro de propósito

**Tela:** troque `post` por `get` numa rota que grava. Por exemplo, acrescente esta.

<!-- guarda -->
```diff src/app.titan
     recurso "/clientes" -> clientes
+    get "/clientes/{id}/apagar" -> clientes.remove
```
<!-- falha -->
```sh
titan rotas
```
```saida
permite escrita
```
<!-- desfaz -->

> Um link que apaga. Parece prático, até o navegador abrir o link sozinho para adiantar a página. O Titan sabe que a função grava no banco, e não aceita num `get`.

## Tarefa

> Na página do cliente, mostre as ordens dele. A consulta tem de ficar num módulo que conheça os dois: qual, `clientes` ou `ordens`?

**Resposta, para você:** `ordens`, que já importa `clientes`. O contrário daria uma volta, e o compilador recusa.

## Fechamento

> Cadastro completo. Na próxima, abrir uma ordem de serviço, escolhendo o cliente numa lista.
