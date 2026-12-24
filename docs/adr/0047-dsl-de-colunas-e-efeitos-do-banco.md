# ADR 0047 — A DSL de colunas e os efeitos `le`/`escreve`

## Status

Aceito (Fase 7, Fatia 4, T150 e T152).

## Contexto

As consultas precisam ser escritas em Titan, e não em SQL num texto. Também
precisam ser tipadas e seguras contra injeção. Um `GET` que grava é um risco
(a pré-busca do navegador, o link que basta clicar), e uma requisição que
falha no meio não pode deixar o banco pela metade.

## Decisão

- **A consulta é um tipo do checker**, que começa no nome do modelo e se
  encadeia com ponto (`Gasto.onde(valor > 10).ordenar_desc(dia)`):
  - os **passos** não tocam o banco: `onde`, `ordenar`, `ordenar_desc`,
    `limite`, `pagina`, `agrupar` e `com`;
  - os **fins** vão ao banco: `todos`, `primeiro`, `contar`, `existe`,
    `soma`, `media`, `minimo`, `maximo` e `selecionar({...})`, que monta o
    record do contexto;
  - a consulta não fica em variável, não passa por `print` nem vai ao JSON
    ("termine-a com `todos()`"), e no alvo JS é erro: o banco é do
    servidor.
- **A DSL de colunas:** dentro dos argumentos, o nome de um campo do modelo
  é a coluna. Uma variável com o mesmo nome é erro ("renomeie"), para a
  leitura não depender do escopo. Entram comparações, `and`/`or`/`not`,
  `== nil`, `.contem`, `.comeca_com`, `.em`, `.entre`, partes de data e as
  agregações. Tudo o mais é um valor do programa e vai como parâmetro. A
  expressão que mistura coluna e conta do programa é recusada.
  - **Conferido na compilação:** os tipos de cada lado, `== nil` em coluna
    que não aceita nulo, a agregação no `onde`, a consulta agrupada que
    não termina em `selecionar`, e o `atualizar`/`excluir` em massa de
    consulta com `limite` ou `agrupar`.
- **Os efeitos `le` e `escreve`** entram no reticulado do ADR 0033 e são
  inferidos pelo mesmo grafo de chamadas. Os fins e o `buscar` leem;
  `criar`, `salvar`, `excluir`, `ligar`, `desligar` e o massa escrevem.
  - O componente que toca no banco é erro (o seu HTML tem de sair igual nos
    dois alvos).
  - O **`get` que escreve é erro**, pelo controlador ou por um middleware.
    A saída explícita é `permite escrita` na rota, e a tabela de rotas
    marca `[escreve]`.
- **Transação por requisição:** quem escreve roda em
  `titan_db::transacao`, guardada num `task_local` (sem passar conexão de
  função em função), **dentro** do lock do estado do programa (ADR 0037):
  - o erro, o 422 de uma gravação ou um erro de execução desfazem o banco
    e o estado juntos;
  - no SQLite, `BEGIN IMMEDIATE`;
  - no Postgres, cada escrita vai num `SAVEPOINT`, para o erro de campo
    não invalidar o resto da requisição.
  - Quem só lê não abre transação.

## Consequências

- Injeção de SQL só seria possível pelo próprio `titan-db`. A T155
  conferiu aspas, curingas, barra invertida, `;` e comentários nos três
  bancos.
- O autor vê na tabela de rotas quem grava, e o compilador recusa o `GET`
  que grava sem a marca.
- `ligar` e `desligar` na relação muitos para muitos são idempotentes, e o
  `excluir` leva as ligações. Excluir o que tem dependentes é 422 no `id`.
- Uma transação longa segura o lock do estado. Por ora isso é aceito,
  porque o estado é pequeno e a escrita é rara perto da leitura.
