# Aula 18 · Buscar, filtrar e contar

**Módulo 3: O banco de dados** · 9 min · pasta `~/curso/assistencia`

**Ao final, o aluno** faz uma caixa de busca e um filtro por situação.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais e o `titan servir` rodando.

## Abertura

> Com quatro ordens, uma lista resolve. Com quatro mil, você precisa perguntar. Hoje: busca, filtro e contagem.

## 1. A busca de clientes

```diff src/clientes.titan
 componente ClientesLista
     prop clientes: {Cliente}
+    prop busca: string
     visao "clientes_lista.html"
 end
 
-function lista(): ClientesLista
-    return {clientes = Cliente.ordenar(nome).todos()}
+function lista(busca: string?): ClientesLista
+    if busca ~= nil then
+        return {
+            clientes = Cliente.onde(nome.procura(busca) or telefone.contem(busca)).ordenar(nome).limite(50).todos(),
+            busca = busca
+        }
+    end
+    return {clientes = Cliente.ordenar(nome).limite(50).todos(), busca = ""}
 end
```

> O parâmetro `busca` é opcional e não está no caminho da rota. Então ele vem depois da interrogação do endereço, como eu prometi na aula 15.

> O `procura` é o da caixa de busca: não liga para maiúscula nem para acento. O `contem` compara letra por letra, bom para o telefone. E o `limite` protege: nunca traga a tabela inteira.

```html src/clientes_lista.html
<moldura.Moldura titulo="Clientes">
  <h1>Clientes</h1>
  <form action={rota("clientes.lista")} method="get" role="search">
    <label for="busca">Nome ou telefone</label>
    <input id="busca" name="busca" type="search" value={busca}>
    <button>Buscar</button>
  </form>
  {#se #clientes == 0}<p>Ninguém encontrado.</p>{/se}
  <ul>
    {#para c em clientes}
      <li>{c.nome} · {c.telefone}{#se c.email ~= nil} · {c.email}{/se}</li>
    {/para}
  </ul>
</moldura.Moldura>
```

> O formulário é do tipo `get`: ele só monta o endereço. Por isso dá para guardar a busca nos favoritos.

```sh
titan servir
```
<!-- abre /clientes?busca=ana 200 "Ana Souza" !"Caio Lima" "value=\"ana\"" -->
<!-- abre /clientes?busca=6666 200 "Bia Prado" !"Ana Souza" -->
<!-- abre /clientes?busca=zeca 200 "Ninguém encontrado" -->

**Tela:** busque `ANA`, depois `6666`, depois `zeca`.

## 2. O filtro por situação

```diff src/ordens.titan
 componente OrdensLista
     prop ordens: {Ordem}
+    prop titulo: string
+    prop quantas: integer
+    prop total: decimal
     visao "ordens_lista.html"
     estilo "ordens.css"
 end
@@
-function lista(): OrdensLista
-    return {ordens = Ordem.ordenar_desc(entrada).com(cliente).todos()}
+function lista(em: Situacao?): OrdensLista
+    if em ~= nil then
+        return {
+            ordens = Ordem.onde(situacao == em).ordenar_desc(entrada).com(cliente).limite(100).todos(),
+            titulo = descreve(em),
+            quantas = Ordem.onde(situacao == em).contar(),
+            total = Ordem.onde(situacao == em).soma(valor)
+        }
+    end
+    return {
+        ordens = Ordem.ordenar_desc(entrada).com(cliente).limite(100).todos(),
+        titulo = "Ordens de serviço",
+        quantas = Ordem.contar(),
+        total = Ordem.soma(valor)
+    }
 end
```

> O parâmetro é do tipo `Situacao?`. Ele vem do endereço, como texto, e o Titan só aceita uma das quatro. Se alguém inventar uma quinta, nem chega na função.

> O `contar` e o `soma` são contas feitas pelo banco. Não traga mil linhas para somar aqui.

**Tela:** `src/ordens_lista.html`: o título e o menu de filtros.

```diff src/ordens_lista.html
-  <h1>Ordens de serviço</h1>
+  <h1>{titulo}</h1>
+  <nav class="filtros" aria-label="Situação">
+    <a href={rota("ordens.lista")}>Todas</a>
+    <a href={rota("ordens.lista") .. "?em=Recebida"}>Recebidas</a>
+    <a href={rota("ordens.lista") .. "?em=EmConserto"}>Em conserto</a>
+    <a href={rota("ordens.lista") .. "?em=Pronta"}>Prontas</a>
+    <a href={rota("ordens.lista") .. "?em=Entregue"}>Entregues</a>
+  </nav>
+  <p>{quantas} {#se quantas == 1}ordem{:senao}ordens{/se}, {formata.moeda(total, "BRL")}</p>
```

```diff src/ordens.css
+.filtros { display: flex; flex-wrap: wrap; gap: 0.5rem 1rem; }
 .rolagem { overflow-x: auto; }
```

```sh
titan servir
```
<!-- abre /ordens 200 "4 ordens, R$ 940,00" "Notebook" -->
<!-- abre /ordens?em=Pronta 200 "1 ordem, R$ 180,00" "Bia Prado" !"Notebook" -->
<!-- abre /ordens?em=Perdida 422 "esperava Situacao (Recebida, EmConserto, Pronta ou Entregue)" -->

**Tela:** clique nos filtros. Depois mude o endereço à mão para `?em=Perdida`.

> A resposta diz até quais eram as opções. Eu não escrevi nada para isso.

## 3. O que mais dá para perguntar

**Tela:** mostre no editor, sem rodar.

```titan
Ordem.onde(valor >= 100.00 and situacao ~= Entregue).todos()
Ordem.onde(entrada.entre(inicio, fim)).contar()
Ordem.ordenar(entrada).primeiro()
Ordem.ordenar_desc(id).pagina(2, 20).todos()
```

> Comparações, `and` e `or`, entre duas datas, o primeiro, e a página dois de vinte em vinte. Tudo conferido na compilação: se a coluna não existe, não compila.

> E uma palavra sobre segurança. O que o usuário digita vai para o banco separado do comando. Aquele ataque famoso, o de injeção de SQL, não tem por onde entrar.

**Tela:** busque um cliente por `' OR 1=1 --`.

<!-- abre /clientes?busca=%27%20OR%201%3D1%20-- 200 "Ninguém encontrado" -->

## Erro de propósito

<!-- guarda -->
```diff src/ordens.titan
-        total = Ordem.soma(valor)
+        total = Ordem.soma(aparelho)
```
<!-- falha -->
```sh
titan rotas
```
```saida
soma
```
<!-- desfaz -->

> Somar o nome do aparelho? Ele não deixa nem compilar.

## Tarefa

> Faça um filtro "atrasadas": as que estão em conserto e entraram há mais de sete dias. Dica: calcule a data antes, com `tempo.soma_dias`, e compare com `entrada`.

## Fechamento

> O modelo que a gente fez já está ficando curto. Na próxima, mudamos o banco sem perder o que está dentro.
