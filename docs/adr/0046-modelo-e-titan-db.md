# ADR 0046 — `modelo`, o runtime `titan-db` e o Active Record

## Status

Aceito (Fase 7, Fatia 4, T148, T149 e T151).

## Contexto

O Titan Web precisa de um ORM: tabelas declaradas no código, consultas
tipadas e gravação com as regras do record. O mesmo programa deve rodar no
SQLite, no Postgres e no MySQL com o mesmo resultado, e o navegador nunca
pode receber o que é só do servidor.

## Decisão

- **`modelo Nome ... end`** é desaçucarado num `record` (como o componente,
  ADR 0041). O record ganha `id: integer` (padrão 0), as colunas e, antes de
  cada relação "pertence a", a coluna `X_id`. A tabela fica nos metadados
  (`MetaModelo`): o nome em snake_case ou o de `tabela`, as colunas
  tipadas e as relações.
  - **Modificadores:** `unico`, `indice`, `privado`, `automatico` (data e
    data e hora) e `casas N`. As regras de validação (ADR 0035) valem como
    em qualquer record.
  - **Relações:** "pertence a" (`categoria: Categoria`), "tem muitos" (o
    inverso, no mesmo módulo) e "muitos para muitos" (`{Tag}` dos dois
    lados, com a tabela de ligação `a_b`). A relação é do tipo
    `Relacao<T>`: lida sem ser carregada, aborta dizendo para usar
    `com(...)`; não entra no literal, e atribuir a ela é erro.
  - **`privado`** fica fora do JSON e do navegador. Um modelo não é corpo
    nem query de rota, e não sai de `json.decodifica`: o dado de fora chega
    num record declarado.
- **`titan-db`**, sobre sqlx 0.9, com um `enum Banco` e um pool por
  dialeto, cada um atrás da feature do driver (`[web] bancos` escolhe quais
  entram no build).
  - A consulta é uma árvore (`Consulta`, `Expr`) que vira o `Sql` do
    dialeto. **Todo valor é parâmetro**, inclusive `LIMIT`.
  - **Para os três bancos darem o mesmo resultado:**
    - o texto compara byte a byte (`COLLATE "C"`, `utf8mb4_bin`, o
      `BINARY` e o `GLOB` do SQLite);
    - o decimal com mais casas que a coluna é erro, e não arredonda calado;
    - o nulo vem antes na ordem crescente;
    - a soma de inteiro volta a inteiro, e a média de coluna exata é
      dividida no Rust (o `AVG` do MySQL tem só 4 casas a mais);
    - a `data_hora` é lida em UTC.
- **Active Record** (T151):
  - `Gasto.criar(dados)` aceita um literal ou um record com os campos (o
    que não pode vir em massa é erro de compilação);
  - `Gasto.buscar(id)`, `g:salvar()`, `g:excluir()`, e `atualizar`/
    `excluir` em massa de uma consulta filtrada;
  - `com(rel)` carrega cada relação numa consulta a mais, em blocos de
    1000 ids, nunca uma por linha.
  - Gravar confere as regras antes de ir ao banco. O `unico` e a chave
    estrangeira violados viram o erro do campo (`Erro.campos`), e numa
    rota respondem 422 com `{"erros": {...}}`.

## Consequências

- Um mesmo `modelo` serve ao servidor, às telas (como prop) e à API, e o
  compilador sabe o que o navegador pode ver.
- O programa sem modelo não compila o sqlx, e cada driver só entra quando
  é pedido.
- Não há carregamento preguiçoso: a relação não carregada aborta com o que
  fazer. É mais explícito que o N+1 silencioso, mas pede `com(...)`.
- Muitos para muitos de um modelo com ele mesmo ainda não existe. O erro
  sugere um modelo de ligação.
