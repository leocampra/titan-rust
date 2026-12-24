# Aula 13 · A primeira página de verdade: o componente

**Módulo 2: O primeiro site** · 9 min · pasta `~/curso/assistencia`

**Ao final, o aluno** cria um componente com HTML e CSS separados e mostra dados nele.

**Deixe pronto antes de gravar:** o `titan servir` rodando num terminal.

## Abertura

> No Titan, um pedaço de página se chama componente. Ele tem três partes: os dados que recebe, o HTML e o CSS. Hoje a página inicial vira um componente.

## 1. O módulo do site

**Tela:** arquivo novo, `src/site.titan`.

```titan src/site.titan
-- As páginas públicas da loja.
import decimal
import formata

record Servico
    nome: string
    descricao: string
    preco: decimal
    dias: integer
end

componente Inicio
    prop servicos: {Servico}
    visao "inicio.html"
    estilo "inicio.css"
end

function servicos(): {Servico}
    return {
        {nome = "Troca de tela", descricao = "Celular de qualquer marca.", preco = 350.00, dias = 2},
        {nome = "Troca de bateria", descricao = "Com peça original.", preco = 180.00, dias = 1},
        {nome = "Limpeza de notebook", descricao = "Poeira, pasta térmica e testes.", preco = 120.00, dias = 1}
    }
end

function inicio(): Inicio
    return {servicos = servicos()}
end
```

> O record é da aula 8. A novidade é o `componente Inicio`. `prop` é o que ele recebe: aqui, a lista de serviços. `visao` é o arquivo do HTML, e `estilo`, o do CSS.

> E a função `inicio` devolve um `Inicio` do mesmo jeito que se faz um record: chaves e o nome de cada campo. Quem devolve um componente, responde uma página.

## 2. O HTML

**Tela:** arquivo novo, `src/inicio.html`.

```html src/inicio.html
<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Assistência da Bia</title>
</head>
<body>
<main>
  <h1>Assistência da Bia</h1>
  <p>Conserto de celular, notebook e tablet, com garantia de 90 dias.</p>
  <h2>Serviços</h2>
  <ul class="servicos">
    {#para s em servicos}
      <li>
        <strong>{s.nome}</strong>
        <span>{s.descricao}</span>
        <span class="preco">{formata.moeda(s.preco, "BRL")}</span>
        <span>{#se s.dias == 1}Pronto no mesmo dia{:senao}Pronto em {s.dias} dias{/se}</span>
      </li>
    {/para}
  </ul>
</main>
</body>
</html>
```

> É HTML comum, com três coisas do Titan. Entre chaves, um valor: o nome do serviço. `{#para s em servicos}` repete o trecho para cada serviço, e fecha com `{/para}`. E `{#se}`, `{:senao}`, `{/se}` escolhem o que aparece.

> O `formata.moeda` escreve o dinheiro do jeito brasileiro.

## 3. O CSS

**Tela:** arquivo novo, `src/inicio.css`.

```css src/inicio.css
main { max-width: 60rem; margin: 0 auto; padding: 1rem; font-family: system-ui, sans-serif; line-height: 1.5; }
.servicos { display: grid; grid-template-columns: repeat(auto-fit, minmax(15rem, 1fr)); gap: 1rem; padding: 0; list-style: none; }
.servicos li { display: grid; gap: 0.3rem; padding: 1rem; border: 1px solid #d8d8de; border-radius: 0.6rem; }
.preco { font-size: 1.3rem; font-weight: 700; color: #14532d; }
```

> Esse CSS vale só para este componente. Se outra página tiver uma classe `preco`, uma não estraga a outra. O Titan cuida disso.

## 4. Ligar tudo

```toml titan.toml
[pacote]
nome = "assistencia"
principal = "src/app.titan"

[modulos]
site = "src/site.titan"
```

```titan src/app.titan
-- As rotas do sistema: cada endereço e a função que responde.
import site

rotas web
    get "/" -> site.inicio
    get "/horario" -> horario
end

function horario(): string
    return "<h1>Horário</h1><p>De segunda a sexta, das 9h às 18h.</p>"
end
```

> Módulo novo, linha nova no `titan.toml`. Import, e a rota aponta para `site.inicio`.

**Tela:** atualize o navegador.

```sh
titan servir
```
<!-- abre / 200 "Troca de tela" "R$ 350,00" "Pronto em 2 dias" "Pronto no mesmo dia" -->

> Olha aí. Três cartões, e o HTML foi escrito uma vez só.

**Tela:** `Ctrl+U`, o código da página.

> E veja o código que chegou no navegador: HTML pronto. Não tem JavaScript montando a página. Abre rápido e o Google lê.

## Erro de propósito

**Tela:** no HTML, troque `s.preco` por `s.valor` e salve.

<!-- guarda -->
```diff src/inicio.html
-        <span class="preco">{formata.moeda(s.preco, "BRL")}</span>
+        <span class="preco">{formata.moeda(s.valor, "BRL")}</span>
```
<!-- falha -->
```sh
titan rotas
```
```saida
inicio.html
```
<!-- desfaz -->

> O erro é dentro do HTML, e ele diz o arquivo, a linha e a coluna. Na maioria dos frameworks, um nome errado no HTML só mostra um espaço vazio. Aqui não compila.

## Tarefa

> Acrescente o campo `garantia`, em dias, ao serviço, e mostre no cartão. Repare em como o compilador guia você.

## Fechamento

> Uma página está boa. Mas toda página vai repetir o começo e o fim. Na próxima: a moldura.
