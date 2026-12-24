# ADR 0041 — Componentes e templates desaçucarados em Titan comum

## Status

Aceito (Fase 7, Fatia 3, T135–T138).

## Contexto

Um framework web com SSR e SPA precisa desenhar a mesma página no servidor
(Rust) e no navegador (JavaScript). Se o render tiver duas implementações,
uma em cada alvo, elas vão divergir no escape, na ordem, nos números, e a
página que o navegador monta por cima da do servidor deixa de bater. Um nó
novo de "componente" e de "template" no checker e nos dois codegens
multiplicaria o trabalho por três.

## Decisão

- **`componente Nome ... end`** (props com regras, `estado` com valor
  inicial, funções, `visao "x.html"`, `estilo "x.css"`) é desaçucarado no
  parser em Titan comum:
  - `record Nome` com as props: é o tipo que o controlador devolve;
  - `record NomeInstancia` com props e estado;
  - `NomeInstancia.novo(props)`;
  - um método por função, com `x` reescrito para `self.x`.
- **O template vira dois nós comuns:** o método
  `NomeInstancia:titan_visao(titan_filhos: string): string`, que acumula
  as partes e as junta, e a função `titan_render_nome(props, filhos)`. O
  servidor e o navegador desenham com **o mesmo código**, compilado para os
  dois alvos, e o oráculo de render (T138) confere a igualdade.
- **A linguagem do template:** `{exp}` escapado, `{#se}`/`{:senao se}`/
  `{:senao}`, `{#para x em xs}`/`{:vazio}`, `{@filhos}`, `<Outro prop={x}>`
  e `<modulo.Outro>`, `onclick={f}`.
- **CSP por construção:** `<script>`, `<style>`, o atributo `style` e
  evento com JavaScript inline são erros de compilação, cada um com o que
  fazer. Atributo de URL que começa com dado passa por `titan_url`
  (`javascript:` vira `#`).
- **Erros com a posição no `.html`:** as expressões vão ao checker com a
  linha deslocada (`1_000_000 × (k + 1)`), e o driver devolve a posição real
  e traduz a mensagem para os termos do template.
- **Um componente só calcula e desenha:** as funções não podem ser
  assíncronas, falíveis nem ler o estado do módulo. Os dados vêm do
  controlador, como props.
- **`{#para k, v em map}` é erro:** a ordem de um map é a do `HashMap` no
  Rust e a da inserção no JS, e as duas páginas sairiam diferentes.

- **Os `aria-*` de verdadeiro ou falso saem sempre** (T198), com `"true"` ou
  `"false"`. Nos outros atributos, o `false` tira o atributo; num
  `aria-pressed`, isso diria ao leitor de tela que o botão não é de ligar.

## Consequências

- O checker, o LSP, os efeitos e os dois codegens tratam o componente sem
  saber dele: o que vale para função e record vale para ele.
- A paridade do render é a mesma do resto da linguagem (ADR 0036): um
  defeito de paridade é um defeito do alvo JS, pego pelos oráculos.
- O preço do render como texto é refazer a string inteira do componente a
  cada evento (ADR 0042). Para componentes do tamanho de uma tela isso é
  barato. Uma lista enorme com um contador ao lado pede dois componentes
  (ou uma ilha).
