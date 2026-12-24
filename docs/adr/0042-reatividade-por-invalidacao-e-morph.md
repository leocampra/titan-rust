# ADR 0042 — Reatividade por invalidação e morph, sem DOM virtual

## Status

Aceito (Fase 7, Fatia 3, T138). Substitui a "invalidação por trechos" do
detalhamento da F3.

## Contexto

Depois de um evento, o navegador precisa mostrar o novo estado do
componente. As saídas conhecidas são sinais com dependências finas (Solid,
Svelte 5), DOM virtual (React) ou refazer o HTML e aplicar a diferença
(htmx/idiomorph, Hotwire). A primeira exige um compilador de dependências e
um runtime próprio. A segunda, um segundo render que não é o do servidor.

## Decisão

- **Todo evento invalida o componente inteiro:** a função chamada muda o
  estado, e o runtime chama de novo o `titan_visao` (o mesmo código do
  servidor, ADR 0041) e aplica o HTML novo no DOM.
- **Morph posição por posição** (`componente.js`): o HTML novo é lido num
  `<template>`, ou pelo `DOMParser` quando é um documento inteiro, e
  comparado com os nós que já existem. Um nó só é trocado se mudar o tipo,
  a tag ou a `data-chave`. Atributos e textos são atualizados no lugar. Não
  há DOM virtual: o DOM real é o estado anterior.
- **Campos:** `value`, `checked` e `selected` só acompanham o atributo
  quando o template o muda. O que o usuário digitou fica.
- **Eventos delegados na raiz** (`data-t-click="f"`): nada de ouvinte por
  nó, nada de JavaScript inline (ADR 0041). Um evento de dentro de outra
  raiz (`data-titan-raiz`, a ilha) é dela, e o morph de quem a contém só a
  troca quando as props dela mudam.
- **Montar por cima do HTML do servidor não troca nenhum nó:** como o
  render é o mesmo, a primeira passada não acha diferença.

## Consequências

- O runtime do componente cabe em ~1,2 KB com gzip (minificado, ADR 0044).
- Uma lista reordenada troca mais nós do que uma reconciliação por chave
  faria. `data-chave` resolve os casos em que a identidade do nó importa
  (foco, animação).
- O custo de um evento é o render do componente. Fica como está até um caso
  real pedir mais. O caminho seria guardar trechos do template, sem mudar a
  sintaxe.
