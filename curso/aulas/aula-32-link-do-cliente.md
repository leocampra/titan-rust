# Aula 32 · O link do cliente

**Módulo 7: Além da página** · 8 min · pasta `~/curso/assistencia`

**Ao final, o aluno** cria um endereço assinado, que abre uma única ordem, sem login e com prazo.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais, o `titan servir` rodando e a conta da Bia aberta.

## Abertura

> "Já ficou pronto?" O telefone toca com essa pergunta vinte vezes por dia. Hoje o cliente ganha um endereço para olhar sozinho.

> A ideia ruim é `/acompanhar/1`. Trocou o um por dois, viu o aparelho do vizinho. A ideia boa é um endereço que ninguém consegue inventar.

## 1. O passe

**Tela:** `src/ordens.titan`.

```diff src/ordens.titan
 import tempo
+import texto
+import token
 import web
@@
 componente OrdensMostra
     prop ordem: Ordem
+    prop endereco: string
     prop aviso: string?
     visao "ordens_mostra.html"
     estilo "ordens.css"
 end
+
+-- O que o cliente vê, sem entrar: só o que é preciso para acompanhar.
+componente Acompanhar
+    prop aparelho: string
+    prop situacao: string
+    prop entrada: data
+    visao "acompanhar.html"
+    estilo "ordens.css"
+end
@@
+-- O endereço que vai para o cliente. Vale por 90 dias.
+function endereco_do_cliente(id: integer): string
+    local passe = token.assina("acompanhar a ordem", texto.de_inteiro(id), 90 * 24 * 60)
+    return web.url(rota("ordens.acompanhar", passe))
+end
+
+function acompanhar(passe: string): Acompanhar?
+    local numero? = token.confere("acompanhar a ordem", passe)
+    if numero ~= nil then
+        local ordem? = Ordem.buscar(texto.para_inteiro(numero))
+        if ordem ~= nil then
+            return {aparelho = ordem.aparelho, situacao = descreve(ordem.situacao), entrada = ordem.entrada}
+        end
+    end
+    return nil
+end
+
 function mostra(u: contas.Usuario, id: integer): OrdensMostra?
     local ordem? = acha(u, id)
     if ordem ~= nil then
-        return {ordem = ordem, aviso = sessao.aviso()}
+        return {ordem = ordem, endereco = endereco_do_cliente(id), aviso = sessao.aviso()}
     end
```

> `token.assina` recebe três coisas: para que serve, o que vai dentro e por quantos minutos vale. Ele devolve um texto comprido, assinado com o segredo do sistema. Qualquer um pode ler. Ninguém consegue mudar.

> O `token.confere` devolve o que estava dentro, ou `nil`: se mexeram, se venceu ou se foi feito para outra coisa.

> E olhe o que a página pública recebe: o aparelho, a situação e o dia. Nem nome, nem telefone, nem valor. Esse endereço vai circular em conversa de celular. Menos é melhor.

## 2. A página pública

```html src/acompanhar.html
<moldura.Moldura titulo="Seu conserto">
  <h1>{aparelho}</h1>
  <p><span class="situacao">{situacao}</span></p>
  <p>Entrou em {formata.data(entrada)}.</p>
  <p>Guarde este endereço: ele mostra sempre a situação do momento.</p>
</moldura.Moldura>
```

```diff src/ordens_mostra.html
+  <h2>Endereço para o cliente</h2>
+  <p><a href={endereco}>Abrir</a>, ou copie e mande:</p>
+  <p><input class="endereco" readonly value={endereco} aria-label="Endereço para o cliente"></p>
   <h2>Foto</h2>
```

```diff src/app.titan
     post "/ordens/{id}/foto" -> ordens.guarda_foto
+    get "/acompanhar/{passe}" -> ordens.acompanhar
```

```diff src/ordens.css
 dt { font-weight: 600; }
+.endereco { box-sizing: border-box; width: 100%; max-width: 36rem; padding: 0.4rem; }
```

## 3. Testar

```sh
titan servir
```
<!-- envia /entrar -> /entrar {"email": "bia@loja.exemplo", "senha": "a loja abre as nove"} 303 /ordens -->
<!-- captura passe /ordens/3 value="http://[^/]+/acompanhar/([^"]+)" -->
<!-- sai -->
<!-- abre /acompanhar/{passe} 200 "Notebook" "Em conserto" !"Caio Lima" !"320" -->

**Tela:** copie o endereço e abra numa janela anônima.

> Sem login, e só esta ordem.

**Tela:** mude uma letra no meio do endereço.

<!-- abre /acompanhar/x{passe} 404 -->

> Não encontrado. A assinatura não bate.

## Erro de propósito

**Tela:** pare o servidor, abra um terminal **sem** o `source ambiente.sh`, só com o banco, e suba.

> Sem o `TITAN_SEGREDO`, o Titan inventa uma chave a cada vez que sobe, e avisa. Os endereços que você já mandou param de funcionar, e todo mundo sai da conta. No servidor, o segredo é sempre o mesmo, e guardado.

## Tarefa

> Mostre na página pública a garantia, só quando a ordem já foi entregue. Isso é um dado que o cliente pode ver?

## Fechamento

> O cliente tem o endereço, se alguém lembrar de mandar. Na próxima, o sistema manda.
