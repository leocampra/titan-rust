# ADR 0052 — Senha, token, limite de tentativas e o login na sessão

## Status

Aceito (Fase 7, Fatia 6, T170, T171 e T187).

## Contexto

O ADR 0049 deixou um risco em aberto: a sessão mora no cookie, e uma cópia
capturada antes da saída vale até expirar. A F6 traz o login, e com ele as
senhas, os links por e-mail e a defesa contra quem testa senhas. O servidor
continua sendo um binário só, sem Redis.

## Decisão

- **`senha`** (só no servidor):
  - `resumo(s)` é o argon2id com os parâmetros da OWASP (19 MiB, 2 passadas,
    1 via), no formato PHC, com um sal novo;
  - `confere(s, resumo)` com um resumo vazio confere contra um falso: quem não
    tem conta gasta o mesmo tempo de quem tem;
  - `refazer(resumo)` diz que os parâmetros mudaram, e o programa refaz o
    resumo na entrada seguinte;
  - o cálculo roda fora do executor, um por núcleo: cem entradas juntas não
    pedem 1,9 GB;
  - `comum(s)` diz se a senha está entre as mais usadas ou é uma repetição ou
    sequência. A lista vai no binário, só com um pedaço do SHA-256 de cada
    senha: a conferência não sai do servidor, e o repositório não leva as
    senhas em texto.
- **`token`:**
  - `novo()` e `resumo(t)` para o que se guarda no banco (só o resumo);
  - `assina(proposito, dados, minutos)` e `confere(proposito, t)` para o link
    de um e-mail: HMAC-SHA256, com a chave separada por propósito. O link de
    trocar a senha não serve para confirmar o e-mail.
- **`limite.tenta(chave, maximo, segundos)`:** uma janela deslizante na
  memória do processo, com teto de chaves. Cheio, recusa.
- **`req:ip()`** só acredita no `X-Forwarded-For` que vem de uma faixa de
  `TITAN_PROXIES`.
- **O login:**
  - `sessao.entra(id, versao, lembrar)` grava o usuário, a versão e a hora no
    cookie cifrado, e troca o segredo do CSRF;
  - sem uso, vale 2 horas, ou 30 dias com `lembrar`. O teto de 30 dias desde a
    entrada, o uso não renova (ASVS 3.3.2);
  - **a revogação:** o usuário tem `versao_da_sessao` no banco. Trocar a senha
    ou "sair de todos os aparelhos" a soma, e o cookie da versão velha não
    vale mais.

## Consequências

- Ler o usuário custa uma consulta por requisição que o usa: é o preço da
  revogação.
- O limite é por processo. Com três réplicas, quem tenta tem três vezes mais
  tentativas; quem precisa de um limite global o põe no proxy.
- A troca de `TITAN_SEGREDO` derruba as sessões e os links em andamento.
