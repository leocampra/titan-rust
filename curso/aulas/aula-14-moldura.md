# Aula 14 · A moldura, os links e os arquivos públicos

**Módulo 2: O primeiro site** · 9 min · pasta `~/curso/assistencia`

**Ao final, o aluno** tem uma moldura para todas as páginas, um menu e um logo.

**Deixe pronto antes de gravar:** o `titan servir` rodando; o arquivo `logo.svg` (está em `curso/arquivos/`).

## Abertura

> Todas as páginas têm o mesmo topo e o mesmo rodapé. Se você copiar, um dia muda o telefone e esquece uma. Hoje isso vira um componente que abraça os outros.

## 1. A moldura

**Tela:** três arquivos novos.

```titan src/moldura.titan
-- O que cerca todas as páginas: o <head>, o topo e o rodapé.
componente Moldura
    prop titulo: string
    visao "moldura.html"
    estilo "moldura.css"
end
```

```html src/moldura.html
<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{titulo} · Assistência da Bia</title>
<link rel="icon" href="/publico/logo.svg">
</head>
<body>
<header class="topo">
  <a class="marca" href={rota("site.inicio")}><img src="/publico/logo.svg" alt="" width="28" height="28"> Assistência da Bia</a>
  <nav aria-label="Principal"><a href={rota("site.sobre")}>Sobre</a></nav>
</header>
<main>{@filhos}</main>
<footer class="rodape">Rua das Flores, 100 · (11) 4002-8922</footer>
</body>
</html>
```

```css src/moldura.css
body { margin: 0; font-family: system-ui, sans-serif; line-height: 1.5; color: #1c1c1f; }
.topo { display: flex; flex-wrap: wrap; gap: 0.5rem 1.5rem; align-items: center; padding: 0.8rem 1rem; border-bottom: 1px solid #d8d8de; }
.topo nav { display: flex; flex-wrap: wrap; gap: 1rem; align-items: center; }
.marca { display: flex; gap: 0.5rem; align-items: center; font-weight: 700; color: inherit; text-decoration: none; }
main { max-width: 60rem; margin: 0 auto; padding: 1rem; }
.rodape { padding: 1rem; border-top: 1px solid #d8d8de; color: #55555e; }
```

> A palavra-chave é `{@filhos}`. É o buraco onde entra o conteúdo de cada página.

> E olhe os links. Em vez de escrever o endereço, eu escrevo `rota("site.inicio")`: o nome da função. Se um dia o endereço mudar, o link muda junto. E se a página deixar de existir, não compila. Acabou o link quebrado.

## 2. As páginas dentro da moldura

```html src/inicio.html
<moldura.Moldura titulo="Início">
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
</moldura.Moldura>
```

```html src/sobre.html
<moldura.Moldura titulo="Sobre">
  <h1>Sobre a loja</h1>
  <p>Consertamos aparelhos no bairro desde 2015.</p>
  <p>De segunda a sexta, das 9h às 18h.</p>
</moldura.Moldura>
```

> Usar um componente é como usar uma tag: o nome do módulo, ponto, o nome dele. O que está dentro vira os filhos.

**Tela:** `src/inicio.css`: apague a primeira linha, a do `main`, que agora é da moldura.

```diff src/inicio.css
-main { max-width: 60rem; margin: 0 auto; padding: 1rem; font-family: system-ui, sans-serif; line-height: 1.5; }
 .servicos { display: grid; grid-template-columns: repeat(auto-fit, minmax(15rem, 1fr)); gap: 1rem; padding: 0; list-style: none; }
```

**Tela:** `src/site.titan`: a linha do import e a página nova.

```diff src/site.titan
 import decimal
 import formata
+import moldura
@@
 componente Inicio
     prop servicos: {Servico}
     visao "inicio.html"
     estilo "inicio.css"
 end
+
+componente Sobre
+    visao "sobre.html"
+end
@@
 function inicio(): Inicio
     return {servicos = servicos()}
 end
+
+function sobre(): Sobre
+    return {}
+end
```

```toml titan.toml
[pacote]
nome = "assistencia"
principal = "src/app.titan"

[modulos]
moldura = "src/moldura.titan"
site = "src/site.titan"
```

```titan src/app.titan
-- As rotas do sistema: cada endereço e a função que responde.
import site

rotas web
    get "/" -> site.inicio
    get "/sobre" -> site.sobre
end
```

## 3. Os arquivos públicos

> Falta o logo. Imagem, ícone e PDF vão numa pasta chamada `publico`. O que está nela fica no ar em `/publico/` mais o nome do arquivo: é o endereço que eu já deixei na moldura.

```sh
mkdir -p publico
```
<!-- copia logo.svg publico/logo.svg -->

**Tela:** copie o `logo.svg` para a pasta e atualize o navegador.

```sh
titan servir
```
<!-- abre / 200 "<title>Início · Assistência da Bia</title>" "Troca de tela" "Rua das Flores" -->
<!-- abre /sobre 200 "desde 2015" "href=\"/\"" -->
<!-- abre /publico/logo.svg 200 "<svg" -->

> Cuidado: tudo o que está em `publico` qualquer pessoa vê. Nada de planilha de cliente ali.

## Erro de propósito

**Tela:** no `moldura.html`, escreva `rota("site.contato")` e salve.

<!-- guarda -->
```diff src/moldura.html
-  <nav aria-label="Principal"><a href={rota("site.sobre")}>Sobre</a></nav>
+  <nav aria-label="Principal"><a href={rota("site.contato")}>Sobre</a></nav>
```
<!-- falha -->
```sh
titan rotas
```
```saida
site.contato
```
<!-- desfaz -->

> Link para uma página que não existe: não compila. Esse é um dos meus preferidos.

## Tarefa

> Crie a página de contato e ponha no menu.

## Fechamento

> Na próxima aula, uma página para cada serviço, com o endereço mudando.
