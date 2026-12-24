# ADR 0053 — O usuário por tipo, e as contas como código do programa

## Status

Aceito (Fase 7, Fatia 6, T172, T173, T174 e T181).

## Contexto

O Django e o Laravel trazem o usuário pronto dentro do framework. O programa
que quer outro campo, outra regra ou outra mensagem luta contra ele. O Rails 8
e o Breeze do Laravel mudaram de ideia: geram o código, e ele passa a ser do
programa. A D7 pede que nada aconteça às escondidas.

## Decisão

- **`usuario -> contas.atual`** nas rotas diz quem fez a requisição. A função
  é `(web.Requisicao): U?`, com `U` um record ou modelo do programa.
- **O tipo do parâmetro é a exigência.** O controlador ou middleware que
  recebe `u: U` só roda com usuário; o que recebe `u: U?` roda sempre. Não há
  decorador para esquecer:
  - sem usuário, uma rota `web` responde 303 para a rota de entrar, com a
    volta, e uma `api`, 401 com `WWW-Authenticate: Bearer`;
  - a função roda uma vez por requisição, e só nas rotas que usam o usuário.
- **`titan gerar autenticacao`** escreve no projeto o módulo de contas, os
  templates, a migração e as rotas, e não sobrescreve nada. Dali em diante o
  código é do programa.
- **A autorização** gerada: grupos com permissões, e as permissões são um
  `enum` do programa. A política de um modelo é uma função comum, e a consulta
  começa pelo dono (`onde(dono_id == u.id and id == x)`): o de outra pessoa dá
  404, e não 403.
- **O que o módulo gerado garante, e o teste do gerador confere:**
  - a mesma mensagem e o mesmo tempo com e sem conta, na entrada e no "esqueci
    a senha";
  - o link de trocar a senha vale uma hora e uma vez;
  - o de confirmar o e-mail abre uma página com um botão: um programa que abre
    os links para conferi-los não confirma nada;
  - a troca de senha avisa por e-mail e tira os outros aparelhos.
- **`web.url(caminho)`** monta os links com o `TITAN_URL`, e nunca com o `Host`
  do pedido: com ele, quem pedisse a troca de senha de outra pessoa escolheria
  para onde o link do e-mail aponta.

## Consequências

- Uma correção no módulo gerado não chega sozinha aos programas que já o
  têm. As peças perigosas (resumo, assinatura, limite) ficam no framework, e
  essas chegam.
- Cada programa tem o seu tipo de usuário: um módulo de terceiros que
  precisasse dele teria de recebê-lo por parâmetro.
