# Aula 19 · Mudar o banco sem perder os dados

**Módulo 3: O banco de dados** · 8 min · pasta `~/curso/assistencia`

**Ao final, o aluno** acrescenta uma coluna numa tabela com dados, confere o SQL e sabe voltar atrás.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais; o `titan servir` **parado**.

## Abertura

> O sistema está no ar, com mil ordens dentro, e o dono pede um campo novo. É a hora em que muita gente perde dados. Hoje a gente faz isso com calma.

## 1. O campo novo

**Tela:** `src/ordens.titan`. A garantia, em dias.

```diff src/ordens.titan
     entrada: data       indice
+    garantia: integer   minimo 0, maximo 365, padrao 90
 end
```

```sh
titan migracao criar garantia
```
```saida
criada: migracoes/0003_garantia.toml
  + coluna ordem.garantia: inteiro
```

**Tela:** abra a migração no editor.

> E as ordens que já existem? Elas ganham noventa, que é o `padrao` do campo. Está escrito aqui, em `preencher`.

## 2. O SQL, antes de rodar

```sh
titan migracao sql 3
```
```saida
ALTER TABLE
```

> Se você conhece SQL, confira. Ele mostra como fica em cada banco: Postgres, MySQL e SQLite. A mesma receita serve para os três.

## 3. Aplicar, conferir e voltar

```sh
titan servir
./assistencia migracao estado
```
```saida
0001_inicial
0002_ordem
0003_garantia
```

> O servidor aplicou ao subir, por causa do `TITAN_MIGRAR` que a gente deixou no `ambiente.sh`. E o `estado` diz o que este banco já tem.

**Tela:** pare o servidor antes destes dois.

```sh
./assistencia migracao reverter
./assistencia migracao aplicar
```
```saida
0003_garantia
```

> Reverter desfaz a última. Cuidado: ao tirar uma coluna, o que estava nela vai embora. No servidor de verdade, cópia de segurança antes, sempre.

> E uma regra: migração que já foi para o servidor não se edita. Errou? Crie outra.

## 4. A página da ordem

**Tela:** para ver a garantia, a ordem ganha a página dela.

```html src/ordens_mostra.html
<moldura.Moldura titulo={"Ordem " .. ordem.id}>
  <p><a href={rota("ordens.lista")}>Todas as ordens</a></p>
  <h1>Ordem {ordem.id}: {ordem.aparelho}</h1>
  <p><span class="situacao">{descreve(ordem.situacao)}</span></p>
  <dl>
    <dt>Cliente</dt><dd>{ordem.cliente.nome}, {ordem.cliente.telefone}</dd>
    <dt>Defeito</dt><dd>{ordem.defeito}</dd>
    <dt>Entrada</dt><dd>{formata.data(ordem.entrada)}</dd>
    <dt>Valor</dt><dd>{formata.moeda(ordem.valor, "BRL")}</dd>
    <dt>Garantia</dt><dd>{ordem.garantia} dias</dd>
  </dl>
</moldura.Moldura>
```

```diff src/ordens.titan
     visao "ordens_lista.html"
     estilo "ordens.css"
 end
+
+componente OrdensMostra
+    prop ordem: Ordem
+    visao "ordens_mostra.html"
+    estilo "ordens.css"
+end
@@
         quantas = Ordem.contar(),
         total = Ordem.soma(valor)
     }
 end
+
+-- A ordem `qual`, já com o cliente. Dentro do `onde`, `id` é a coluna.
+local function acha(qual: integer): Ordem?
+    return Ordem.onde(id == qual).com(cliente).primeiro()
+end
+
+function mostra(id: integer): OrdensMostra?
+    local ordem? = acha(id)
+    if ordem ~= nil then
+        return {ordem = ordem}
+    end
+    return nil
+end
```

```diff src/ordens.css
 .situacao { padding: 0.1rem 0.6rem; border-radius: 1rem; background: #ececf1; white-space: nowrap; }
+dt { font-weight: 600; }
+dd { margin: 0 0 0.6rem; }
```

```diff src/ordens_lista.html
-            <td>{o.aparelho}</td>
+            <td><a href={rota("ordens.mostra", o.id)}>{o.aparelho}</a></td>
```

```diff src/app.titan
     get "/ordens" -> ordens.lista
+    get "/ordens/{id}" -> ordens.mostra
```

```sh
titan servir
```
<!-- abre /ordens/3 200 "Notebook" "90 dias" "Caio Lima" -->
<!-- abre /ordens/99 404 "não existe na loja" -->

**Tela:** abra uma ordem antiga.

> Noventa dias, numa ordem que foi criada antes de o campo existir.

## Erro de propósito

**Tela:** mude o tipo de um campo que já está no banco e tente criar a migração.

<!-- guarda -->
```diff src/ordens.titan
-    garantia: integer   minimo 0, maximo 365, padrao 90
+    garantia: data
```
<!-- falha -->
```sh
titan migracao criar
```
```saida
garantia
```
<!-- desfaz -->

> Transformar um número em data não tem uma resposta certa, então ele não adivinha. A saída é um campo novo, copiar o que der e só depois apagar o velho.

## Tarefa

> Acrescente `observacao`, um texto opcional, na ordem. Crie a migração e mostre na página só quando tiver alguma coisa escrita.

## Fechamento

> O banco está pronto. Só que quem escreve nele ainda são as sementes. No próximo módulo, os formulários.
