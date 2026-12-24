# Aula 26 · O gerador: um cadastro inteiro em um comando

**Módulo 5: Contas e segurança** · 7 min · pasta `~/curso/assistencia`

**Ao final, o aluno** gera um cadastro com páginas, dono, banco e testes, e muda o que quiser nele.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais; o `titan servir` **parado**.

## Abertura

> Clientes e ordens você fez à mão, e foi de propósito: agora você sabe o que cada linha faz. A loja precisa controlar as peças. E esse, o Titan escreve.

## 1. Gerar

```sh
titan gerar recurso Peca dono:contas.Usuario nome:string 'preco:decimal(12,2)' estoque:integer
```
```saida
criada: migracoes/0006_pecas.toml
```

**Tela:** mostre os arquivos novos no editor: `src/pecas.titan`, os quatro `src/pecas_*.html` e `testes/pecas.titan`.

> Nome do modelo, e cada campo com o tipo. O primeiro é o `dono`: com ele, o gerador faz tudo o que a gente fez na aula passada. Ele escreveu o módulo, as páginas, o CSS, a migração e os testes. E achou a nossa moldura e usou.

**Tela:** abra `src/pecas.titan`.

> Leia comigo. É o mesmo desenho que você fez: modelo, record do formulário, a `acha` com o usuário, lista, novo, cria. Não tem nada escondido. Esse código agora é seu.

## 2. Usar

```sh
titan servir
```

**Tela:** entre na conta e abra `/pecas`: cadastre uma peça.

<!-- envia /entrar -> /entrar {"email": "bia@loja.exemplo", "senha": "a loja abre as nove"} 303 /ordens -->
<!-- envia /pecas/novo -> /pecas {"nome": "Tela 6 polegadas", "preco": "189,90", "estoque": "4"} 303 /pecas/1 -->
<!-- abre /pecas 200 "Tela 6 polegadas" "189.90" -->

## 3. Mudar

> Ele acerta a estrutura, e a regra fina é sua. Preço de graça e estoque negativo, por exemplo, aqui não fazem sentido.

```diff src/pecas.titan
 record DadosDePeca
     nome: string    tamanho 1..200
-    preco: decimal  minimo -9999999999.99, maximo 9999999999.99
-    estoque: integer
+    preco: decimal  minimo 0.01, maximo 9999999999.99
+    estoque: integer  minimo 0
 end
```

**Tela:** na lista e na página da peça, o dinheiro do nosso jeito.

```sh
sed -i 's/{peca.preco}/{formata.moeda(peca.preco, "BRL")}/' src/pecas_lista.html src/pecas_mostra.html
sed -i 's/^import web$/import web\nimport formata/' src/pecas.titan
```
<!-- envia /pecas/novo -> /pecas {"nome": "Bateria", "preco": "80", "estoque": "-1"} 303 /pecas/novo -->
<!-- abre /pecas 200 "R$ 189,90" !"Bateria" -->

```diff src/moldura.html
     <a href={rota("clientes.lista")}>Clientes</a>
+    <a href={rota("pecas.lista")}>Peças</a>
```

## 4. Os testes que vieram junto

```sh
titan testar
```
```saida
ok      pecas.
testes passaram
```

> Testes prontos: cria, recusa o que falta, edita, exclui, e confere que uma conta não vê o que é da outra. E os das contas, que vieram na aula 24. Eles rodam num banco separado, só deles. O seu não é tocado.

## Erro de propósito

<!-- falha -->
```sh
titan gerar recurso Peca nome:string
```
```saida
o programa já tem um tipo ou componente 'Peca': escolha outro nome.
```

> Rodei de novo sem querer. Ele não passa por cima do que você já mudou: ou escreve tudo, ou não escreve nada.

## Tarefa

> Rode `titan gerar` sozinho e leia as opções. Gere um cadastro de fornecedores.

## Fechamento

> Na próxima aula você vira o atacante: vamos tentar quebrar o nosso próprio sistema.
