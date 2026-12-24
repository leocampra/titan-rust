# Aula 28 · O painel: as contas no banco

**Módulo 6: Páginas que respondem** · 9 min · pasta `~/curso/assistencia`

**Ao final, o aluno** agrupa e soma no banco e mostra o resultado num painel.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais, o `titan servir` rodando e a conta da Bia aberta.

## Abertura

**Tela:** você, na câmera.

> Toda manhã o dono da loja faz três perguntas: o que tem na bancada, quanto tenho a receber e o que está atrasado. Hoje isso vira a primeira tela do dia.

## 1. As perguntas

**Tela:** arquivo novo, `src/painel.titan`.

```titan src/painel.titan
-- O painel: o que tem na bancada, quanto há a receber e o que atrasou.
import contas
import formata
import moldura
import ordens
import tempo

-- Uma linha da conta que o banco faz.
record PorSituacao
    situacao: ordens.Situacao
    quantas: integer
    total: decimal
end

-- Uma linha do quadro, pronta para a página.
record Linha
    nome: string
    quantas: integer
    total: decimal
end

componente Painel
    prop linhas: {Linha}
    prop na_bancada: integer
    prop a_receber: decimal
    prop atrasadas: {ordens.Ordem}
    visao "painel.html"
    estilo "painel.css"
end

function mostra(u: contas.Usuario): Painel
    local grupos: {PorSituacao} = ordens.Ordem.onde(dono_id == u.id)
        .agrupar(situacao)
        .selecionar({situacao = situacao, quantas = contar(), total = soma(valor)})

    local linhas: {Linha} = {}
    for g in grupos do
        linhas[#linhas + 1] = {nome = ordens.descreve(g.situacao), quantas = g.quantas, total = g.total}
    end

    local limite = tempo.soma_dias(tempo.hoje("America/Sao_Paulo"), -7)
    return {
        linhas = linhas,
        na_bancada = ordens.Ordem.onde(dono_id == u.id and situacao ~= ordens.Entregue).contar(),
        a_receber = ordens.Ordem.onde(dono_id == u.id and situacao ~= ordens.Entregue).soma(valor),
        atrasadas = ordens.Ordem.onde(dono_id == u.id and situacao == ordens.EmConserto and entrada < limite)
            .ordenar(entrada).com(cliente).limite(20).todos()
    }
end
```

> A parte nova é o `agrupar`. Em vez de trazer mil ordens e contar aqui, eu peço ao banco: junte por situação e, de cada grupo, me dê quantas são e a soma do valor. Voltam no máximo quatro linhas.

> O `selecionar` monta um record meu, com os nomes que eu escolhi. Se um nome não bater, não compila.

## 2. A página

```html src/painel.html
<moldura.Moldura titulo="Painel">
  <h1>Painel</h1>
  <div class="numeros">
    <p><strong>{na_bancada}</strong> na bancada</p>
    <p><strong>{formata.moeda(a_receber, "BRL")}</strong> a receber</p>
    <p><strong>{#atrasadas}</strong> {#se #atrasadas == 1}atrasada{:senao}atrasadas{/se}</p>
  </div>
  <h2>Por situação</h2>
  <table>
    <thead><tr><th scope="col">Situação</th><th scope="col">Ordens</th><th scope="col">Valor</th></tr></thead>
    <tbody>
      {#para l em linhas}
        <tr><td>{l.nome}</td><td>{l.quantas}</td><td>{formata.moeda(l.total, "BRL")}</td></tr>
      {/para}
    </tbody>
  </table>
  {#se #atrasadas > 0}
    <h2>Há mais de 7 dias em conserto</h2>
    <ul>
      {#para o em atrasadas}
        <li><a href={rota("ordens.mostra", o.id)}>{o.aparelho} de {o.cliente.nome}</a>, desde {formata.data(o.entrada)}</li>
      {/para}
    </ul>
  {/se}
</moldura.Moldura>
```

```css src/painel.css
.numeros { display: grid; grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr)); gap: 1rem; }
.numeros p { margin: 0; padding: 1rem; border: 1px solid #d8d8de; border-radius: 0.6rem; }
.numeros strong { display: block; font-size: 1.6rem; }
table { width: 100%; max-width: 36rem; border-collapse: collapse; }
th, td { padding: 0.5rem; text-align: left; border-bottom: 1px solid #d8d8de; }
```

## 3. Ligar e ver

```sh
sed -i 's/^ordens = .*/&\npainel = "src\/painel.titan"/' titan.toml
```

**Nota para você:** no vídeo, escreva a linha `painel = "src/painel.titan"` no `titan.toml`, no editor.

```diff src/app.titan
 import ordens
+import painel
@@
     get "/sobre" -> site.sobre
+    get "/painel" -> painel.mostra
```

```diff src/moldura.html
   <nav aria-label="Principal">
+    <a href={rota("painel.mostra")}>Painel</a>
     <a href={rota("ordens.lista")}>Ordens</a>
```

```sh
titan servir
```
<!-- envia /entrar -> /entrar {"email": "bia@loja.exemplo", "senha": "a loja abre as nove"} 303 /ordens -->
<!-- abre /painel 200 "Notebook de Caio Lima" "Em conserto" "R$ 320,00" "a receber" -->

**Tela:** `/painel`. Avance uma ordem e volte: os números mudam.

## Erro de propósito

**Tela:** no `selecionar`, peça o aparelho, que não está no grupo.

<!-- guarda -->
```diff src/painel.titan
-        .selecionar({situacao = situacao, quantas = contar(), total = soma(valor)})
+        .selecionar({situacao = aparelho, quantas = contar(), total = soma(valor)})
```
<!-- falha -->
```sh
titan rotas
```
```saida
aparelho
```
<!-- desfaz -->

> De um grupo de dez ordens, qual aparelho? A pergunta não tem resposta, e ele diz isso agora, não com o cliente na frente.

## Tarefa

> Acrescente quanto a loja recebeu neste mês: a soma das ordens entregues desde `tempo.inicio_do_mes`.

## Fechamento

> O painel responde. Na próxima, ele responde sem recarregar a página.
