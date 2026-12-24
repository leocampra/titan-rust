# ADR 0056 — Tarefas e agendador no banco do programa

## Status

Aceito (Fase 7, Fatia 6, T178, T179 e T186).

## Contexto

Mandar um e-mail dentro da requisição a deixa lenta e, se a transação voltar,
mente. O Rails 8 trocou o Redis pelo banco (Solid Queue), e o Django ganhou o
`django.tasks`. O servidor do Titan é um binário só e já tem um banco.

## Decisão

- **`tarefas ... end`** no módulo principal liga um nome a uma função, e
  **`tarefa("nome", args)`** é conferida como o `rota(...)`: o nome, o número e
  o tipo dos argumentos.
- **A fila é uma tabela do mesmo banco.** A tarefa entra na transação da
  requisição: só existe se ela der certo.
- **Tomar é empurrar o prazo.** O trabalhador soma uma tentativa e empurra o
  `rodar_em` 60 s para a frente, numa transação curta (`FOR UPDATE SKIP
  LOCKED` no Postgres e no MySQL), e renova o prazo enquanto roda. Se o
  processo morrer, outro a toma. O número da tentativa é a posse: quem perdeu
  a tarefa não a conclui.
- **O que a tarefa grava e a saída dela da fila são uma transação só.**
- **Três tentativas**, com 30 s e 5 min; depois, a linha fica na tabela, com o
  erro.
- **O agendador** calcula cada vez pelos múltiplos do intervalo no relógio, ou
  pela hora em `TITAN_FUSO`, e não pela hora em que o processo subiu. A linha
  da tarefa em `titan_agenda` só anda para a frente, e quem a avança é quem
  roda aquela vez.
- **Quem trabalha:** o próprio servidor (`TITAN_TRABALHADORES`) ou processos
  `./app trabalhar`.
- **O SQLite em WAL** (T186): no diário padrão, quem lê barra quem grava, e a
  fila sob carga dava "database is locked". O `synchronous` segue o FULL.
- **Quem grava no SQLite espera em fila** (T198). O SQLite deixa um gravar por
  vez e não tem fila: quem espera tenta de novo de tempos em tempos. Num disco
  lento, com muitos gravando, alguém passava dos 5 s sem ter a vez, e a
  requisição falhava. O `titan-db` põe os do mesmo processo em ordem de chegada,
  por arquivo. Entre processos (o servidor e um `./app trabalhar`), segue a
  espera do SQLite, agora de 15 s.

## Consequências

- Para o banco, a tarefa vale exatamente uma vez. Para o mundo de fora, ao
  menos uma: um e-mail que saiu antes de o processo morrer sai de novo.
- A fila disputa o banco com o site. Milhares de tarefas por segundo pedem
  outra coisa.
- Se o relógio da máquina voltar, o agendador espera a hora chegar de novo.
- Um banco SQLite tem os arquivos `-wal` e `-shm` ao lado. A cópia de um banco
  no ar se faz com `VACUUM INTO` ou `.backup`, e o WAL não serve para uma
  pasta de rede.
