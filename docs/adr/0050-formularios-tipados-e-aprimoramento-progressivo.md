# ADR 0050 — Formulários tipados, PRG e aprimoramento progressivo

## Status

Aceito (Fase 7, Fatia 5, T162–T165 e T168).

## Contexto

O formulário HTML é o caminho mais robusto para alterar dados: funciona sem
JavaScript, leva o token CSRF e volta com os erros. Escrito à mão, ele
repete o que o record já diz (os campos, os tipos, as regras) e diverge
dele. Com JavaScript, o usuário espera ver o erro sem recarregar e sem
perder o que digitou. Uma tela (Fatia 3) roda no navegador, onde o token e
a reexibição do servidor não chegam.

## Decisão

- **PRG** (T162): o envio de formulário pelo navegador que falha com
  erros de campo (a conversão, as regras, o `unico` do banco) grava os
  erros e o que veio no flash do framework e responde 303 para a página
  dele.
  - O destino é o `_volta`, se for um caminho deste site; senão, o
    `Referer` do mesmo host; senão, `/`. Não há redirecionamento aberto.
  - O flash do framework vale mesmo quando o controlador falhou e desfez a
    sessão.
  - Sem formulário (JSON, a API, o envio do runtime), vale o 422 em JSON.
- **`<form acao={rota("nome", args)}>`** (T163): o template desaçucara o
  formulário a partir da rota e do record do corpo.
  - Sai o `action`, o `method` (com `_metodo` para PUT, PATCH e DELETE), o
    `_csrf`, o `_volta` e `data-titan-form="modulo:Record"`.
  - Cada campo com `name` ganha os atributos do tipo e das regras
    (`type`, `required`, `minlength`, `maxlength`, `min`, `max`, `step`,
    `pattern`), o `value` reenviado e o `{@erro campo}`.
  - O nome que não existe no record, ou do tipo errado para o controle, é
    erro de compilação com a posição no `.html`.
- **A regra D1:** alteração só por página do servidor. É erro:
  - o `<form acao>` de uma rota de alteração num componente que o
    navegador monta (uma tela, uma ilha ou o que elas desenham);
  - a tela cujo controlador escreve no banco.

  O formulário de busca (`get`) vale em qualquer lugar.
- **O `formulario.js`** (T164), só na página que tem um `data-titan-form`,
  aprimora o formulário:
  - ele desliga os balões do navegador (`noValidate`) e decodifica o envio
    com o mesmo esquema do record que o servidor usa. Os erros que o
    cliente sabe aparecem nos `{@erro}`, sem ir ao servidor;
  - os outros envios vão por `fetch`, com `X-Titan-Form: 1`. O 422 em JSON
    mostra os erros no mesmo formulário; o redirecionamento chega como 204
    com `X-Titan-Destino`, e o navegador vai para lá. Os outros erros
    viram uma mensagem no formulário;
  - se a rede falhar, ele cai no envio comum.

  O oráculo do t164 compara o servidor e o Node em 300 envios. Sem
  JavaScript, tudo funciona como HTML, com o PRG.
- **Os erros vêm juntos** (T198): quando um campo não se lê ("abc" num número),
  as regras dos que se leram são conferidas mesmo assim, no servidor e no
  navegador. Antes, a pessoa corrigia o número e só então sabia do campo vazio
  ao lado. O foco vai para o primeiro campo com erro na ordem da página, e não
  na do record.
- **A vírgula do número digitado** (curso, aula 22). O `type="number"` segue o
  idioma do navegador, e não o da página: num navegador em inglês, quem digitava
  `99,90` gravava 9990, sem erro nenhum.
  - O campo `decimal` ou `float` de um formulário que altera é
    `type="text" inputmode="decimal"`. O `type` que o autor escreve continua
    valendo.
  - `149,90` e `1.149,90` valem no servidor e no navegador. Só a vírgula decide:
    sem ela, o ponto separa as casas. Por isso `1.500` é um e meio, e mil e
    quinhentos se escreve `1500` ou `1.500,00`.
  - O `value` de um formulário de edição sai com a vírgula.
  - Num idioma que separa as casas com o ponto (o inglês), a vírgula é recusada:
    `1,500` não vira um e meio. A query (e o formulário `get`) e o JSON seguem
    só com o ponto.
- **O valor do campo no evento** (T165): a função de um evento recebe
  nada, o valor do campo (`f(valor: string)`, em `<input>`, `<select>` e
  `<textarea>`) ou a caixa marcada (`f(marcada: boolean)`, num checkbox
  ou radio com o `type` escrito). Outro parâmetro é erro de compilação.

## Consequências

- O record é a fonte única: o HTML, o servidor e o navegador validam pelas
  mesmas regras, e o que diverge não compila.
- A tela não altera dados: o formulário de alteração fica numa página SSR
  (a de avaliar, na loja), que a tela abre por um link.
- O `formulario.js` é o único JavaScript de uma página de formulário, e vem
  com hash e na CSP como os outros módulos.
- O 422 do runtime e o PRG do navegador saem do mesmo `invalido()`: o
  programa não escreve dois caminhos.
