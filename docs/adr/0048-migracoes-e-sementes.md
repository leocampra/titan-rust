# ADR 0048 — Migrações por replay de operações neutras, e sementes

## Status

Aceito (Fase 7, Fatia 4, T153–T156).

## Contexto

Os modelos mudam, e o banco de produção tem dados. A mudança tem de ser
revisável, reversível e igual nos três bancos. O MySQL não tem DDL
transacional, e o SQLite não altera quase nada com `ALTER TABLE`. Um
instantâneo do esquema guardado à parte pode divergir dos arquivos.

## Decisão

- **Uma crate pura, `titan-esquema`** (sem conexão), com o esquema, as
  operações, a diferença, o TOML e o DDL de cada banco. O `titanc`, a CLI e
  o `titan-db` usam a mesma: o SQL que `titan migracao sql` mostra é o que o
  binário roda.
- **Um arquivo por migração**, `migracoes/NNNN_nome.toml`, com uma lista de
  `[[operacao]]` neutras:
  - `criar_tabela`, `apagar_tabela`, `adicionar_coluna`, `remover_coluna`,
    `mudar_coluna`, `renomear_coluna` (só à mão), `criar_indice` e
    `remover_indice`;
  - cada uma leva o que a inversa precisa, e reverter aplica as inversas
    de trás para frente.
- **O estado é o replay dos arquivos**, desde o vazio. A diferença entre ele
  e os modelos dá a próxima migração, em fases que valem nos três bancos:
  - os índices saem; as colunas saem ou mudam; as tabelas saem, as
    dependentes primeiro;
  - as tabelas entram, as referenciadas primeiro. Num ciclo de chaves
    estrangeiras, a tabela entra sem a chave, que vem depois;
  - as colunas entram, e depois os índices.
- **Nomes e restrições:**
  - `uq_`, `ix_` e `fk_{tabela}_{coluna}`; acima de 63 bytes, o nome é
    cortado e leva um hash;
  - toda chave estrangeira tem um índice explícito com o mesmo nome. No
    MySQL, a chave e o índice entram e saem num `ALTER` só, atômico;
  - a tabela de ligação tem chave composta;
  - `unico` e `indice` num texto pedem `tamanho` até 768, porque o MySQL
    não indexa texto sem limite.
- **Coluna obrigatória numa tabela com linhas:** a operação leva
  `preencher`, que vem do `padrao` do campo ou do zero do tipo, com aviso.
  A coluna não fica com `DEFAULT`. Esse valor é o único que entra no
  próprio SQL, e vai escapado para cada banco.
- **SQLite:** o que o `ALTER` dele não faz recria a tabela, pelo roteiro da
  documentação: `foreign_keys = OFF` fora da transação, cópia, troca de
  nome, os índices de volta e `foreign_key_check` antes do `COMMIT`.
  Reduzir casas arredonda como o Postgres e o MySQL.
- **Aplicar:**
  - o binário leva as migrações, conferidas na compilação, e ganha
    `./app migracao aplicar|reverter [n]|estado|sql`;
  - a tabela `titan_migracoes` guarda o nome e quando foi aplicada;
  - no Postgres e no SQLite, uma transação por migração, com trava e o
    registro conferido de novo dentro dela (dois `aplicar` ao mesmo tempo
    não aplicam duas vezes);
  - no MySQL, `GET_LOCK`, e a falha desfaz as operações já feitas pelas
    inversas;
  - o servidor não sobe com migração pendente, e diz qual rodar. A aplicada
    que o binário não conhece só aparece no `estado`, porque pode ser um
    binário mais velho, na volta de um deploy.
- **CLI:** `titan migracao criar [nome]|sql|estado`. `construir` e `servir`
  avisam quando os modelos mudaram sem migração.
- **Sementes:** `[web] sementes` aponta um módulo com `function semear()`,
  conferida na compilação. `./app semear` confere as migrações e roda a
  `semear()` numa transação, tudo ou nada. A idempotência é do autor, que
  busca antes de criar.

## Consequências

- A migração é texto revisável no Git, e o mesmo arquivo dá o SQL dos três
  bancos.
- Renomear coluna não é adivinhado: o `criar` avisa quando uma sai e outra
  do mesmo tipo entra, e a renomeação se escreve à mão.
- Mudar o tipo vale entre inteiro, decimal e float (de float, só para
  float) e entre texto e enum. Trocar de família é erro do `criar`, que
  sugere uma coluna nova.
- A matriz dos três bancos (`scripts/testes-bancos.sh`) sobe Postgres 18 e
  MySQL 8.4 no servidor de homologação, roda a suíte e os apaga no fim. A
  loja de exemplo usa modelo, migração e sementes num SQLite.
