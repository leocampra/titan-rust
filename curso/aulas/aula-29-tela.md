# Aula 29 · A tela: trocar sem recarregar

**Módulo 6: Páginas que respondem** · 8 min · pasta `~/curso/assistencia`

**Ao final, o aluno** guarda um estado no navegador e navega entre telas sem recarregar.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais, o `titan servir` rodando e a conta da Bia aberta.

## Abertura

> Clicar num botão e a página inteira piscar é coisa antiga. Você já deve ter usado React ou Vue para resolver isso. Aqui, é o mesmo componente, com uma palavra a mais.

## 1. O estado

**Tela:** `src/painel.titan`.

```diff src/painel.titan
     prop atrasadas: {ordens.Ordem}
+    estado por_valor: boolean = false
+    function mostra_quantas()
+        por_valor = false
+    end
+    function mostra_valor()
+        por_valor = true
+    end
     visao "painel.html"
     estilo "painel.css"
 end
+
+-- O tamanho da barra: quanto `parte` é do maior.
+function maior_total(linhas: {Linha}): decimal
+    local maior: decimal = 0.01
+    for l in linhas do
+        if l.total > maior then
+            maior = l.total
+        end
+    end
+    return maior
+end
+
+function maior_quantidade(linhas: {Linha}): integer
+    local maior = 1
+    for l in linhas do
+        if l.quantas > maior then
+            maior = l.quantas
+        end
+    end
+    return maior
+end
```

> `prop` é o que vem de fora. `estado` é o que muda aqui dentro, no navegador. E as funções do componente mudam o estado. Quando ele muda, o desenho se atualiza sozinho.

## 2. O botão

```diff src/painel.html
   <h2>Por situação</h2>
-  <table>
-    <thead><tr><th scope="col">Situação</th><th scope="col">Ordens</th><th scope="col">Valor</th></tr></thead>
-    <tbody>
-      {#para l em linhas}
-        <tr><td>{l.nome}</td><td>{l.quantas}</td><td>{formata.moeda(l.total, "BRL")}</td></tr>
-      {/para}
-    </tbody>
-  </table>
+  <div class="troca" role="group" aria-label="Medir por">
+    <button type="button" onclick={mostra_quantas} aria-pressed={not por_valor}>Quantidade</button>
+    <button type="button" onclick={mostra_valor} aria-pressed={por_valor}>Valor</button>
+  </div>
+  <table>
+    <tbody>
+      {#para l em linhas}
+        <tr>
+          <th scope="row">{l.nome}</th>
+          {#se por_valor}
+            <td><progress max={maior_total(linhas)} value={l.total} aria-hidden="true"></progress></td>
+            <td>{formata.moeda(l.total, "BRL")}</td>
+          {:senao}
+            <td><progress max={maior_quantidade(linhas)} value={l.quantas} aria-hidden="true"></progress></td>
+            <td>{l.quantas}</td>
+          {/se}
+        </tr>
+      {/para}
+    </tbody>
+  </table>
```

```diff src/painel.css
 table { width: 100%; max-width: 36rem; border-collapse: collapse; }
+progress { width: 100%; min-width: 7rem; accent-color: #14532d; }
+.troca { display: flex; gap: 0.5rem; margin-bottom: 0.8rem; }
+.troca button { padding: 0.4rem 1rem; font: inherit; background: #fff; border: 1px solid #8a8a93; border-radius: 0.4rem; cursor: pointer; }
+.troca button[aria-pressed="true"] { color: #fff; background: #14532d; border-color: #14532d; }
```

> No `onclick` vai o nome de uma função do componente, entre chaves. Não é um texto com JavaScript.

## 3. Uma palavra na rota

```diff src/app.titan
-    get "/painel" -> painel.mostra
+    get "/painel" -> painel.mostra como tela
```

> `como tela`. O servidor continua desenhando a primeira vez, então a página abre rápido e funciona até sem JavaScript. Depois, o navegador assume. O mesmo código em Titan foi traduzido para as duas pontas: Rust no servidor, JavaScript no navegador.

```sh
titan servir
```
<!-- envia /entrar -> /entrar {"email": "bia@loja.exemplo", "senha": "a loja abre as nove"} 303 /ordens -->
<!-- abre /painel 200 "id=\"titan-tela\"" "aria-pressed=\"true\"" "<progress" -->

**Tela:** `F12`, aba Rede. Clique em "Valor" e "Quantidade".

> Nenhum pedido ao servidor. E olhe o tamanho do que foi baixado: poucos quilobytes. Compare com o último projeto que você fez.

## 4. O que não vai para uma tela

> Uma regra do Titan: formulário que grava não mora numa tela. Ele fica numa página do servidor, com a proteção que você viu na aula 27. Tela é para olhar, filtrar e navegar.

> E pense no que você manda: as `props` de uma tela chegam inteiras ao navegador. Não ponha ali o que a pessoa não pode ver.

## Erro de propósito

**Tela:** chame no botão uma função que não existe.

<!-- guarda -->
```diff src/painel.html
-    <button type="button" onclick={mostra_valor} aria-pressed={por_valor}>Valor</button>
+    <button type="button" onclick={mostra_valores} aria-pressed={por_valor}>Valor</button>
```
<!-- falha -->
```sh
titan rotas
```
```saida
o evento `onclick` recebe o nome de uma função do componente 'Painel', entre chaves
```
<!-- desfaz -->

## Tarefa

> Acrescente um botão que mostra só as situações que têm ordem com valor acima de cem reais.

## Fechamento

> E se eu quiser só um pedacinho interativo, numa página comum? É a ilha, na próxima aula.
