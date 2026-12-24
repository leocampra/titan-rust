# ADR 0059 — Traduções conferidas na compilação, e o idioma da requisição

## Status

Aceito (Fase 7, Fatia 6, T184).

## Contexto

A tradução que falta costuma aparecer em produção, como uma chave crua no meio
da página. As telas desenham no servidor e no navegador, e os dois precisam
escrever a mesma data e o mesmo número.

## Decisão

- **Um arquivo por idioma**, `traducoes/<idioma>.toml`, com o `pt-BR` como base.
  `t("chave", {n = total})` tem a chave literal. A chave que falta ou sobra num
  idioma, e o valor que não se passou, são erros de compilação, com o arquivo e
  a linha.
- **O plural** é `{ zero, um, outros }`, sem a tabela do CLDR: cobre as línguas
  que o `formata` conhece.
- **O idioma da requisição** é o que a pessoa escolheu (`idioma.usa`, na
  sessão), ou o do `Accept-Language`, ou o `pt-BR`. A resposta que depende dele
  leva o `Vary`.
- **`formata`** (número, moeda, data) usa uma tabela própria, e não o `Intl`: o
  dele muda com a versão do navegador, e a página do navegador sairia diferente
  da do servidor.
- **O navegador recebe só as mensagens que os componentes usam**, em todos os
  idiomas do programa.
- **`t(...)` no valor inicial de uma variável de módulo é erro:** o texto
  ficaria num idioma só, para todo mundo.

## Consequências

- Uma língua com mais de duas formas de plural (o russo, o árabe) não cabe.
- Uma tarefa não tem requisição: recebe o idioma como argumento.
- Mudar uma tradução pede compilar de novo.
