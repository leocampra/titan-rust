# ADR 0064 — Saúde, prontidão e a implantação sem perder requisição

## Status

Aceito (Fase 7, Fatia 7, T193 e T194). Muda o `/saude` do
[ADR 0038](0038-rotas-e-o-servidor-gerado.md).

## Contexto

Trocar de versão sem derrubar ninguém depende de três partes que não se
conhecem: o servidor, o orquestrador e o proxy. Cada uma precisa saber, na hora
certa, que uma réplica vai sair.

## Decisão

- **Duas perguntas, dois endereços:**
  - `/_titan/saude`: o processo está de pé. Não olha o banco: reiniciar o
    servidor não conserta o banco;
  - `/_titan/pronto`: o banco responde e o servidor não está parando.

  Os dois ficam por fora do programa, sem sessão nem log. Tudo debaixo de
  `/_titan` é reservado, e o `/saude` voltou a ser do programa.
- **`./app saude`** confere o próprio servidor: a imagem não precisa de `curl`.
- **Ao parar,** o `pronto` cai primeiro, o servidor segue atendendo por
  `TITAN_ESPERA_AO_PARAR` segundos, e só então recusa conexões.
- **`TITAN_MIGRAR=1` aplica as migrações ao subir.** Continua desligado por
  padrão: quem opera escolhe. As réplicas esperam a vez numa trava do banco.
- **`titan gerar implantacao`** escreve o `Dockerfile` e o `stack.yml` com o
  que o programa usa, e nada de segredo: a variável que falta é erro do
  `docker stack deploy`, com o nome dela.
- **O Traefik fala com o endereço do serviço,** e não com o de cada réplica. O
  Swarm tira dali a réplica antes de a parar, e o Traefik só relê a lista delas
  de tempos em tempos.

## Consequências

- Com carga, a troca de versão e uma versão quebrada não perderam nenhum de
  23.081 pedidos (`e2e/implantacao/rodar.sh`), num Swarm de uma máquina.
- A migração roda com a versão velha no ar: a coluna só se apaga na versão
  seguinte à que parou de usá-la. O framework não confere isso.
- Durante a troca, a página de uma versão pode pedir o CSS ou o JS à outra. O
  arquivo que mudou entre as duas dá 404 naquela carga, até a página ser
  aberta de novo.
- Só há gerador para o Swarm com o Traefik.
