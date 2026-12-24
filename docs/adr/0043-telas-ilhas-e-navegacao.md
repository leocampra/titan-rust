# ADR 0043 — Telas, ilhas e a navegação entre telas

## Status

Aceito (Fase 7, Fatia 3, T139, T140, T144).

## Contexto

O plano pede SSR ou SPA **por rota, conforme a segurança**. Uma rota de
alteração e o que não precisa de estado no navegador ficam SSR; uma área de
navegação rápida pode ser SPA. Uma página SSR pode precisar de um pedaço
interativo sem virar SPA inteira.

## Decisão

- **`get "/x" -> f como tela`** (só `rotas web`, só `get`, só com um
  componente com `visao` e props com forma JSON):
  - a carga normal é a página do servidor, com o **envelope** no `<head>`
    (`<script type="application/json" id="titan-tela">`: módulo,
    componente, props, com `<`, `>` e `&` escapados) e o `tela.js`;
  - com `Accept: application/vnd.titan.props+json` a resposta é só o
    envelope (`Vary: Accept`);
  - uma rota `get` que **não** é tela responde `204` a esse pedido sem rodar
    o controlador, e o navegador carrega a página inteira. O navegador nunca
    recebe a tabela de rotas.
- **Navegação:** a Navigation API onde houver (o clique em `<a>` e o
  voltar/avançar onde não houver), a troca dentro de uma View Transition, e
  o layout (um componente que desenha o documento inteiro) trocado por morph:
  o `<nav>` continua sendo o mesmo nó.
- **A fatia do cliente:** o navegador recebe só o que os componentes das
  telas e das ilhas alcançam. Controladores, rotas e funções só do servidor
  não vão.
- **Ilhas:** `<X ... carregar="imediato|visivel|ocioso|interacao" />` vira
  `<titan-ilha data-titan-raiz modulo componente carregar data-props>` com o
  HTML do servidor dentro, mais o `ilha.js`.
  - A ilha é raiz desde o servidor e monta no gatilho.
  - Um componente com eventos dentro de outro template **precisa** ser ilha
    (erro de compilação). Sem raiz própria, os eventos dele iriam a quem o
    contém.
- **As props no navegador** são lidas por `props.js` a partir do
  `JSON.parse`, pelos descritores de tipo do código gerado, sem o porte do
  `serde_json` (ADR 0044).
- **Uma tela que chega pela navegação e tem ilha:** o `<script>` do
  `ilha.js` veio no HTML lido pelo `DOMParser`, que nunca executa script, e
  o `tela.js` importa o `ilha.js` (defeito achado pelo Playwright, T144).
- **Marcadores:** `data-titan-tela` no `<html>` quando a tela monta e
  `data-titan-montada` na ilha montada.

## Consequências

- Sem JavaScript, toda tela e toda ilha são HTML do servidor que funciona
  (os links navegam, o conteúdo está lá).
- Uma rota com dados sensíveis pode ficar SSR sem perder a navegação das
  telas ao redor: o 204 resolve a passagem.
- `rota(controlador, args)` para escrever os links fica para a F5, com os
  formulários.
