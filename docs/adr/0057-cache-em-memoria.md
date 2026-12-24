# ADR 0057 — O cache na memória do processo, ligado à requisição

## Status

Aceito (Fase 7, Fatia 6, T180).

## Contexto

Uma página cara (um painel com somas) não precisa ser refeita a cada visita.
Um cache que não acompanha a transação guarda o que nunca foi confirmado.

## Decisão

- **`cache.le`, `cache.guarda(chave, valor, segundos)` e `cache.esquece`**,
  sobre texto. Um record vai por `json.codifica`: a forma guardada é a do JSON,
  e um campo novo não quebra o que já está lá.
- **O prazo é obrigatório** (de 1 segundo a 366 dias).
- **O teto** (`TITAN_CACHE_MB`, 64) conta os textos e o custo da tabela.
  Cheio, sai o que está há mais tempo sem ser lido.
- **O que a requisição guarda só entra se ela der certo.** O que ela esquece
  sai na hora e de novo na confirmação: outra requisição pode ter guardado o
  valor velho no meio.
- **Só a falha desfaz.** Uma recusa que o controlador responde
  (`web.status(409)`) confirma o banco, e o cache acompanha.

## Consequências

- Cada processo tem o seu. Com mais de uma réplica, `esquece` só vale na que o
  chamou, e as outras esperam o prazo: use prazos curtos.
- O cache some quando o processo para. Nada pode depender de ele existir.
