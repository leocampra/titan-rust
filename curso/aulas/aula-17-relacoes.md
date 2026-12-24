# Aula 17 · Uma ordem pertence a um cliente

**Módulo 3: O banco de dados** · 9 min · pasta `~/curso/assistencia`

**Ao final, o aluno** liga duas tabelas e usa um `enum` como coluna.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais e o `titan servir` rodando.

## Abertura

> Uma ordem de serviço sem dono não serve para nada. Hoje a gente liga as duas tabelas, e usa o enum da aula 10 para a situação.

## 1. O modelo da ordem

**Tela:** arquivo novo, `src/ordens.titan`.

```titan src/ordens.titan
-- As ordens de serviço.
import clientes
import formata
import moldura

enum Situacao
    Recebida
    EmConserto
    Pronta
    Entregue
end

modelo Ordem
    cliente: clientes.Cliente
    aparelho: string    tamanho 2..80
    defeito: string     tamanho 3..500
    situacao: Situacao
    valor: decimal      minimo 0, casas 2
    entrada: data       indice
end

componente OrdensLista
    prop ordens: {Ordem}
    visao "ordens_lista.html"
    estilo "ordens.css"
end

function descreve(s: Situacao): string
    local nome: string = match s with
        Recebida then "Recebida"
        EmConserto then "Em conserto"
        Pronta then "Pronta"
        Entregue then "Entregue"
    end
    return nome
end

function lista(): OrdensLista
    return {ordens = Ordem.ordenar_desc(entrada).com(cliente).todos()}
end
```

> Olhe a primeira linha do modelo: `cliente`, do tipo `clientes.Cliente`. É só isso. No banco vira uma coluna `cliente_id`, e o banco não aceita uma ordem de cliente que não existe.

> A `situacao` é o enum. No banco ela fica como texto, mas ninguém consegue gravar uma situação que não está na lista.

> E na consulta, `com(cliente)`: traga as ordens já com os clientes. São duas idas ao banco, e não uma por ordem. Se eu esquecer, e usar o nome do cliente, daqui a pouco a gente vê o que acontece.

```html src/ordens_lista.html
<moldura.Moldura titulo="Ordens">
  <h1>Ordens de serviço</h1>
  {#se #ordens == 0}
    <p>Nenhuma ordem por aqui.</p>
  {:senao}
    <div class="rolagem">
    <table>
      <thead><tr><th scope="col">Nº</th><th scope="col">Aparelho</th><th scope="col">Cliente</th><th scope="col">Situação</th><th scope="col">Entrada</th><th scope="col" class="numero">Valor</th></tr></thead>
      <tbody>
        {#para o em ordens}
          <tr>
            <td>{o.id}</td>
            <td>{o.aparelho}</td>
            <td>{o.cliente.nome}</td>
            <td><span class="situacao">{descreve(o.situacao)}</span></td>
            <td>{formata.data(o.entrada)}</td>
            <td class="numero">{formata.moeda(o.valor, "BRL")}</td>
          </tr>
        {/para}
      </tbody>
    </table>
    </div>
  {/se}
</moldura.Moldura>
```

```css src/ordens.css
.rolagem { overflow-x: auto; }
table { width: 100%; border-collapse: collapse; }
th, td { padding: 0.5rem; text-align: left; border-bottom: 1px solid #d8d8de; }
.numero { text-align: right; font-variant-numeric: tabular-nums; }
.situacao { padding: 0.1rem 0.6rem; border-radius: 1rem; background: #ececf1; white-space: nowrap; }
```

## 2. Ligar, migrar e semear

```diff titan.toml
 clientes = "src/clientes.titan"
+ordens = "src/ordens.titan"
```

```diff src/app.titan
 import clientes
+import ordens
 import site
@@
     get "/clientes" -> clientes.lista
+    get "/ordens" -> ordens.lista
 end
```

```diff src/moldura.html
-  <nav aria-label="Principal"><a href={rota("site.sobre")}>Sobre</a></nav>
+  <nav aria-label="Principal">
+    <a href={rota("ordens.lista")}>Ordens</a>
+    <a href={rota("clientes.lista")}>Clientes</a>
+    <a href={rota("site.sobre")}>Sobre</a>
+  </nav>
```

```titan src/sementes.titan
-- Os dados de exemplo: `./assistencia semear`.
import clientes
import ordens
import tempo

local function cliente(quem: string, fone: string, correio: string?): clientes.Cliente
    local achado? = clientes.Cliente.onde(telefone == fone).primeiro()
    if achado ~= nil then
        return achado
    end
    return clientes.Cliente.criar({nome = quem, telefone = fone, email = correio})
end

local function ordem(de: clientes.Cliente, o_que: string, problema: string, s: ordens.Situacao, quanto: decimal, ha_dias: integer)
    if not ordens.Ordem.onde(cliente_id == de.id and aparelho == o_que).existe() then
        ordens.Ordem.criar({
            cliente_id = de.id,
            aparelho = o_que,
            defeito = problema,
            situacao = s,
            valor = quanto,
            entrada = tempo.soma_dias(tempo.hoje("America/Sao_Paulo"), -ha_dias)
        })
    end
end

function semear()
    local ana = cliente("Ana Souza", "11 98888-1111", "ana@exemplo.com")
    local caio = cliente("Caio Lima", "11 97777-2222", nil)
    local bia = cliente("Bia Prado", "11 96666-3333", "bia@exemplo.com")
    ordem(ana, "Celular", "Tela quebrada", ordens.Recebida, 350.00, 1)
    ordem(ana, "Tablet", "Não carrega", ordens.Entregue, 90.00, 40)
    ordem(caio, "Notebook", "Desliga sozinho", ordens.EmConserto, 320.00, 9)
    ordem(bia, "Celular", "Bateria acaba em uma hora", ordens.Pronta, 180.00, 5)
end
```

> O `tempo.hoje` recebe o fuso, porque "hoje" em São Paulo e no servidor podem ser dias diferentes.

```sh
titan migracao criar
```
```saida
criada: migracoes/0002_
  + tabela ordem
```

**Tela:** com o servidor no ar, no segundo terminal.

```sh
titan servir
./assistencia semear
```
<!-- abre /ordens 200 "Ana Souza" "Em conserto" "R$ 320,00" "Notebook" -->
<!-- abre /clientes 200 "Ana Souza" -->

**Tela:** `/ordens` no navegador.

> Está aí: o nome do cliente veio da outra tabela.

## Erro de propósito

**Tela:** tire o `.com(cliente)` da consulta e atualize a página.

<!-- guarda -->
```diff src/ordens.titan
-    return {ordens = Ordem.ordenar_desc(entrada).com(cliente).todos()}
+    return {ordens = Ordem.ordenar_desc(entrada).todos()}
```
<!-- abre /ordens 500 -->
<!-- registro "com(cliente)" -->
<!-- desfaz -->

> Erro 500. Para quem está no navegador aparece só um código. No terminal está a causa: o cliente não foi carregado, use `com(cliente)`. Outras ferramentas buscariam em silêncio, uma consulta por linha, e a página ficaria lenta sem ninguém saber por quê.

## Tarefa

> Crie a página `/clientes/{id}`, com o nome do cliente e as ordens dele. A consulta é `Ordem.onde(cliente_id == id)`, mas cuidado: o parâmetro não pode ter o nome de uma coluna. O que o compilador diz quando tem?

## Fechamento

> Na próxima, a gente aprende a perguntar ao banco: buscar, filtrar e contar.
