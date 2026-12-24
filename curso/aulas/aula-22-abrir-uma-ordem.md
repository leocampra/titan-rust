# Aula 22 · Abrir uma ordem: lista de escolha, dinheiro e regra sua

**Módulo 4: Formulários** · 9 min · pasta `~/curso/assistencia`

**Ao final, o aluno** faz um formulário com `<select>`, texto longo e valor em dinheiro, e devolve um erro que só ele sabe conferir.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais e o `titan servir` rodando.

## Abertura

> O cliente chegou no balcão com um celular quebrado. Hoje a gente abre a ordem dele.

## 1. Os dados

**Tela:** `src/ordens.titan`.

```diff src/ordens.titan
 import clientes
 import formata
 import moldura
+import sessao
+import tempo
+import web
@@
     garantia: integer   minimo 0, maximo 365, padrao 90
 end
+
+-- O que chega do formulário. A situação e a data não vêm dele: quem decide é o sistema.
+record DadosDeOrdem
+    cliente_id: integer
+    aparelho: string    tamanho 2..80
+    defeito: string     tamanho 3..500
+    valor: decimal      minimo 0
+end
+
+-- Uma linha da lista de clientes do formulário.
+record Opcao
+    id: integer
+    texto: string
+    escolhida: boolean
+end
@@
 componente OrdensMostra
     prop ordem: Ordem
+    prop aviso: string?
     visao "ordens_mostra.html"
     estilo "ordens.css"
 end
+
+componente OrdensNovo
+    prop clientes: {Opcao}
+    visao "ordens_novo.html"
+    estilo "formulario.css"
+end
@@
     local ordem? = acha(id)
     if ordem ~= nil then
-        return {ordem = ordem}
+        return {ordem = ordem, aviso = sessao.aviso()}
     end
     return nil
 end
+
+-- `cliente` vem do link na página de um cliente, e já deixa a pessoa escolhida.
+function novo(cliente: integer?): OrdensNovo
+    local do_link = 0
+    if cliente ~= nil then
+        do_link = cliente
+    end
+    local opcoes: {Opcao} = {}
+    for c in clientes.Cliente.ordenar(nome).limite(500).todos() do
+        opcoes[#opcoes + 1] = {id = c.id, texto = c.nome .. ", " .. c.telefone, escolhida = c.id == do_link}
+    end
+    return {clientes = opcoes}
+end
+
+function cria(d: DadosDeOrdem): web.Resposta
+    if clientes.Cliente.buscar(d.cliente_id) == nil then
+        return web.invalido({["cliente_id"] = "escolha um cliente da lista"})
+    end
+    local ordem = Ordem.criar({
+        cliente_id = d.cliente_id,
+        aparelho = d.aparelho,
+        defeito = d.defeito,
+        situacao = Recebida,
+        valor = d.valor,
+        entrada = tempo.hoje("America/Sao_Paulo")
+    })
+    sessao.avisa("Ordem " .. ordem.id .. " aberta.")
+    return web.redireciona(rota("ordens.mostra", ordem.id))
+end
```

> Duas coisas para reparar. Primeira: a situação não vem do formulário. Toda ordem nasce recebida, e quem decide isso é o sistema.

> Segunda: o número do cliente vem do navegador, e o que vem do navegador pode ser qualquer coisa. Eu confiro se ele existe e, se não existir, respondo com `web.invalido`: o nome do campo e a mensagem. Ela aparece no mesmo lugar das outras.

## 2. O HTML

```html src/ordens_novo.html
<moldura.Moldura titulo="Nova ordem">
  <h1>Nova ordem</h1>
  <form class="ficha" acao={rota("ordens.cria")}>
    <label for="cliente_id">Cliente</label>
    <select id="cliente_id" name="cliente_id">
      <option value="">Escolha</option>
      {#para c em clientes}<option value={c.id} selected={c.escolhida}>{c.texto}</option>{/para}
    </select>
    <label for="aparelho">Aparelho</label>
    <input id="aparelho" name="aparelho">
    <label for="defeito">Defeito</label>
    <textarea id="defeito" name="defeito" rows="4"></textarea>
    <label for="valor">Valor combinado, em reais</label>
    <input id="valor" name="valor">
    <button>Abrir a ordem</button>
  </form>
</moldura.Moldura>
```

**Tela:** os links: na lista de ordens, na página da ordem e na do cliente.

```diff src/ordens_lista.html
   <h1>{titulo}</h1>
+  <p><a href={rota("ordens.novo")}>Nova ordem</a></p>
```

```diff src/ordens_mostra.html
   <h1>Ordem {ordem.id}: {ordem.aparelho}</h1>
+  {#se aviso ~= nil}<p role="status"><strong>{aviso}</strong></p>{/se}
```

```diff src/clientes_mostra.html
-  <p><a href={rota("clientes.edita", cliente.id)}>Editar</a></p>
+  <p><a href={rota("ordens.novo") .. "?cliente=" .. cliente.id}>Abrir uma ordem</a> · <a href={rota("clientes.edita", cliente.id)}>Editar</a></p>
```

```diff src/app.titan
-    get "/ordens" -> ordens.lista
-    get "/ordens/{id}" -> ordens.mostra
+    recurso "/ordens" -> ordens exceto edita, atualiza, remove
```

> A ordem ainda não tem edição nem exclusão, então eu digo: todas, exceto estas três.

## 3. Testar

```sh
titan servir
```

**Tela:** da página da Ana, clique em "Abrir uma ordem". Envie sem o defeito, depois certo.

<!-- captura ana /clientes?busca=ana href="/clientes/(\d+)" -->
<!-- abre /ordens/novo?cliente={ana} 200 "selected>Ana Souza" -->
<!-- envia /ordens/novo -> /ordens {"cliente_id": "{ana}", "aparelho": "Relógio", "defeito": "", "valor": "abc"} 303 /ordens/novo -->
<!-- abre /ordens/novo 200 "deve ter entre 3 e 500 caracteres" "value=\"abc\"" -->
<!-- envia /ordens/novo -> /ordens {"cliente_id": "{ana}", "aparelho": "Relógio", "defeito": "Não liga", "valor": "149,90"} 303 /ordens/5 -->
<!-- abre /ordens/5 200 "Ordem 5 aberta." "R$ 149,90" "Recebida" "Ana Souza" -->

> Digitei o valor com vírgula, como todo mundo digita aqui, e ele entendeu. Tanto faz com ou sem o ponto do milhar.

## Erro de propósito

**Tela:** no navegador, `F12`, mude o `value` de um cliente para `999` e envie.

<!-- envia /ordens/novo -> /ordens {"cliente_id": "999", "aparelho": "Relógio", "defeito": "Não liga", "valor": "10"} 303 /ordens/novo -->
<!-- abre /ordens/novo 200 "escolha um cliente da lista" -->

> Qualquer pessoa pode fazer isso que eu fiz. O navegador é do usuário, não é seu. Por isso a conferência que vale é a do servidor.

## Tarefa

> Faça a página de editar a ordem, com `edita` e `atualiza`. Só o aparelho, o defeito e o valor podem mudar.

## Fechamento

> A ordem nasceu recebida. Na próxima aula, ela anda.
