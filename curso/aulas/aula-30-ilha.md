# Aula 30 · A ilha: um pedaço vivo numa página comum

**Módulo 6: Páginas que respondem** · 7 min · pasta `~/curso/assistencia`

**Ao final, o aluno** põe uma calculadora de parcelas numa página pública, sem transformar o site inteiro.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais e o `titan servir` rodando.

## Abertura

> A página de um serviço é pública e precisa abrir rápido. Só que o cliente quer saber quanto fica em três vezes. Um pedaço com vida, e o resto continua HTML.

## 1. O componente

**Tela:** arquivos novos.

```titan src/parcelas.titan
-- A calculadora de parcelas da página de um serviço.
import decimal
import formata

componente Parcelas
    prop preco: decimal
    estado vezes: integer = 1
    function mais()
        if vezes < 6 then
            vezes = vezes + 1
        end
    end
    function menos()
        if vezes > 1 then
            vezes = vezes - 1
        end
    end
    visao "parcelas.html"
    estilo "parcelas.css"
end

function cada(preco: decimal, vezes: integer): decimal
    return decimal.divide(preco, vezes as decimal, 2)
end
```

```html src/parcelas.html
<div class="parcelas">
  <button type="button" onclick={menos} disabled={vezes == 1} aria-label="Menos parcelas">−</button>
  <output><strong>{vezes}x</strong> de {formata.moeda(cada(preco, vezes), "BRL")}</output>
  <button type="button" onclick={mais} disabled={vezes == 6} aria-label="Mais parcelas">+</button>
</div>
```

```css src/parcelas.css
.parcelas { display: inline-flex; gap: 0.8rem; align-items: center; padding: 0.6rem; border: 1px solid #d8d8de; border-radius: 0.6rem; }
.parcelas button { width: 2.4rem; height: 2.4rem; font: inherit; font-size: 1.2rem; cursor: pointer; }
```

## 2. A ilha

```diff src/servico.html
   <p class="preco">{formata.moeda(servico.preco, "BRL")}</p>
+  <parcelas.Parcelas preco={servico.preco} carregar="visivel" />
```

> É um componente como qualquer outro, com uma palavra a mais: `carregar`. É ela que faz a ilha. `visivel` quer dizer: só baixe o JavaScript quando esse pedaço aparecer na tela. Tem também `interacao`, que espera a pessoa chegar perto, e `imediato`.

```diff src/site.titan
 import moldura
+import parcelas
```

```sh
sed -i 's/^painel = .*/&\nparcelas = "src\/parcelas.titan"/' titan.toml
```

**Nota para você:** no vídeo, escreva a linha `parcelas = "src/parcelas.titan"` no `titan.toml`, no editor.

```sh
titan servir
```
<!-- abre /servicos/tela 200 "<titan-ilha" "1x" "R$ 350,00" -->
<!-- abre /sobre 200 !"type=\"module\"" -->

**Tela:** `/servicos/tela`. Aumente as parcelas.

**Tela:** `F12`, aba Rede: a página "Sobre" não baixa JavaScript nenhum.

> Página sem ilha, nenhum arquivo de JavaScript baixado. Você paga só pelo que usa.

## 3. Página, tela ou ilha?

**Tela:** esta tabela.

| Preciso de | Uso |
|:--|:--|
| Mostrar e gravar dados | página comum: é a maioria |
| Uma área em que se clica o tempo todo | tela |
| Um pedaço interativo numa página comum | ilha |

> Na dúvida, página comum. É a mais simples e a mais segura.

## Erro de propósito

**Tela:** tire o `carregar`.

<!-- guarda -->
```diff src/servico.html
-  <parcelas.Parcelas preco={servico.preco} carregar="visivel" />
+  <parcelas.Parcelas preco={servico.preco} />
```
<!-- falha -->
```sh
titan rotas
```
```saida
carregar
```
<!-- desfaz -->

> Tem botão, e numa página comum ninguém ouviria o clique. Ele avisa e diz o que falta.

## Tarefa

> Faça a parcela mínima ser de cinquenta reais: o botão de mais desliga antes de seis quando não dá.

## Fechamento

> Fim do módulo 6. No próximo, o sistema sai da página: foto, link para o cliente, e-mail e API.
