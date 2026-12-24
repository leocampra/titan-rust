# Aula 15 · Uma página para cada serviço

**Módulo 2: O primeiro site** · 8 min · pasta `~/curso/assistencia`

**Ao final, o aluno** lê um valor do endereço, responde 404 quando não existe e tem a própria página de erro.

**Deixe pronto antes de gravar:** o `titan servir` rodando.

## Abertura

> A loja tem três serviços hoje, e pode ter trinta amanhã. Ninguém vai escrever trinta páginas. Uma página só, que muda conforme o endereço.

## 1. O endereço com um valor

**Tela:** `src/site.titan`: o apelido no serviço, a página e a função.

```titan src/site.titan
-- As páginas públicas da loja.
import decimal
import formata
import moldura

record Servico
    apelido: string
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

componente DetalheDoServico
    prop servico: Servico
    visao "servico.html"
    estilo "inicio.css"
end

componente Sobre
    visao "sobre.html"
end

componente Erro
    prop titulo: string
    prop mensagem: string
    visao "erro.html"
end

function servicos(): {Servico}
    return {
        {apelido = "tela", nome = "Troca de tela", descricao = "Celular de qualquer marca.", preco = 350.00, dias = 2},
        {apelido = "bateria", nome = "Troca de bateria", descricao = "Com peça original.", preco = 180.00, dias = 1},
        {apelido = "limpeza", nome = "Limpeza de notebook", descricao = "Poeira, pasta térmica e testes.", preco = 120.00, dias = 1}
    }
end

function inicio(): Inicio
    return {servicos = servicos()}
end

-- `nil` vira a página de "não encontrado".
function servico(apelido: string): DetalheDoServico?
    for s in servicos() do
        if s.apelido == apelido then
            return {servico = s}
        end
    end
    return nil
end

function sobre(): Sobre
    return {}
end

-- A página de qualquer erro do site.
function erro(status: integer, mensagem: string, id: string): Erro
    if status == 404 then
        return {titulo = "Página não encontrada", mensagem = "Este endereço não existe na loja."}
    end
    return {titulo = "Algo deu errado", mensagem = mensagem .. " Código: " .. id}
end
```

> Repare na função `servico`. Ela recebe `apelido`, um texto, e devolve `DetalheDoServico?`, com interrogação: pode ter ou não. É o opcional da aula 9. Se devolver `nil`, o Titan responde 404 sozinho.

```html src/servico.html
<moldura.Moldura titulo={servico.nome}>
  <p><a href={rota("site.inicio")}>Todos os serviços</a></p>
  <h1>{servico.nome}</h1>
  <p>{servico.descricao}</p>
  <p class="preco">{formata.moeda(servico.preco, "BRL")}</p>
  <p>{#se servico.dias == 1}Pronto no mesmo dia.{:senao}Pronto em {servico.dias} dias.{/se}</p>
</moldura.Moldura>
```

```html src/erro.html
<moldura.Moldura titulo={titulo}>
  <h1>{titulo}</h1>
  <p>{mensagem}</p>
  <p><a href={rota("site.inicio")}>Voltar ao início</a></p>
</moldura.Moldura>
```

## 2. As rotas

```titan src/app.titan
-- As rotas do sistema: cada endereço e a função que responde.
import site

rotas web
    erro -> site.erro
    get "/" -> site.inicio
    get "/servicos/{apelido}" -> site.servico
    get "/sobre" -> site.sobre
end
```

> Entre chaves, a parte que muda. O nome tem de ser igual ao do parâmetro da função. E a linha `erro` diz qual função responde quando algo dá errado: ela recebe o status, a mensagem e um código, que também sai no terminal.

## 3. O link em cada cartão

```diff src/inicio.html
-        <strong>{s.nome}</strong>
+        <strong><a href={rota("site.servico", s.apelido)}>{s.nome}</a></strong>
```

> O `rota` recebe o valor que vai no endereço. Se eu esquecer, não compila.

**Tela:** no navegador, clique em cada serviço e olhe o endereço.

```sh
titan servir
```
<!-- abre / 200 "href=\"/servicos/tela\"" -->
<!-- abre /servicos/bateria 200 "Troca de bateria" "R$ 180,00" !"Troca de tela" -->
<!-- abre /servicos/geladeira 404 "Voltar ao início" -->
<!-- abre /nada 404 "Voltar ao início" -->

**Tela:** agora `/servicos/geladeira`.

> Não existe, e a página de erro é a nossa, com a cara do site.

## 4. O que vem depois da interrogação

**Tela:** só explique, mostrando o endereço `/clientes?busca=ana`.

> Além do caminho, um endereço pode ter filtros depois da interrogação. É igualzinho: um parâmetro a mais na função. Se ele for opcional, o endereço funciona com ele ou sem ele. A gente usa isso na aula 18.

## Erro de propósito

<!-- guarda -->
```diff src/inicio.html
-        <strong><a href={rota("site.servico", s.apelido)}>{s.nome}</a></strong>
+        <strong><a href={rota("site.servico")}>{s.nome}</a></strong>
```
<!-- falha -->
```sh
titan rotas
```
```saida
inicio.html
```
<!-- desfaz -->

> Faltou dizer qual serviço, e ele aponta a linha do HTML.

## Tarefa

> Na página de cada serviço, mostre links para os outros serviços. Dica: passe a lista inteira como mais uma `prop`.

## Fechamento

> Temos um site. Só que os dados estão no código: para mudar um preço, tem de compilar. Está na hora do banco de dados.
