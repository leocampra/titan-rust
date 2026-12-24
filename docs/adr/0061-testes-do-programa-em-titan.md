# ADR 0061 — Os testes do programa são escritos em Titan

## Status

Aceito (Fase 7, Fatia 7, T188 e T189).

## Contexto

Um programa web se testa pelo que faz: a página, o banco, o e-mail. Fazer isso
de fora, por HTTP, é lento e não alcança uma função. Uma linguagem de testes à
parte seria mais uma para aprender.

## Decisão

- **Nenhuma declaração nova.** Cada `testes/*.titan` é um módulo, e cada
  `function teste_x()` dele é um teste. Uma função com outro nome é apoio, e
  uma fábrica é uma função comum.
- **A capability `teste` só existe em `testes/`.** O executável dos testes é
  outro pacote, e o do programa não muda.
- **Um processo por teste**, com um SQLite novo, já migrado, e uma pasta de
  arquivos só dele. O estado, o cache, os limites e a sessão começam do zero
  sem o autor limpar nada, e um laço sem fim só derruba o teste dele.
- **O navegador de mentira** pede as páginas ao roteador do programa, dentro
  do processo, por todas as camadas do servidor.
- **O CSRF é dispensado ali**, e não imitado: é do framework, que já o testa.
  Um pedido da rede não tem como trazer a dispensa.
- **As variáveis `TITAN_*` de quem chama não chegam aos testes.** Um teste não
  pode, por engano, falar com o banco de produção.

## Consequências

- Os 12 testes da loja rodam em 0,6 s; o que demora é compilar (2,1 s, com o
  programa sem otimizar e as dependências prontas).
- O que muda de um banco para outro não aparece: os testes são sempre no
  SQLite.
- O teste não vê o estado de módulo do servidor que o navegador usa: confere
  pela página ou pelo banco.
