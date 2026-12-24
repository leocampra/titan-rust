# ADR 0060 — O login por um provedor OIDC

## Status

Aceito (Fase 7, Fatia 6, T185).

## Contexto

Uma empresa com um Keycloak não quer mais uma senha. O protocolo tem muitas
opções, e quase todas as falhas conhecidas vêm de conferir de menos.

## Decisão

- **Duas funções:** `oidc.inicia("empresa", rota("volta"))` e
  `oidc.conclui(req): oidc.Identidade?`. Só o fluxo do código de autorização,
  com PKCE, `state` e `nonce` sempre.
- **Os três saem de um segredo por tentativa**, guardado na sessão, que vale 10
  minutos e uma vez.
- **O token é conferido por inteiro:** a assinatura (RS, PS, ES e Ed25519;
  nunca `none` nem HMAC), o emissor, o cliente, a validade, o `nonce` e o `iss`
  da volta. As chaves são lidas de novo quando o provedor as troca.
- **O programa liga a pessoa pelo provedor e pelo assunto**, e não pelo e-mail:
  dois assuntos com o mesmo e-mail são duas pessoas.
- **`nil` é a desistência; o erro é a falha.** Quem fechou a tela do provedor
  volta para a entrada. O token que não confere é 500, com o motivo no log.
- **A configuração** está no `titan.toml`; o segredo, só no ambiente. O emissor
  e o cliente podem mudar por ambiente, porque o da homologação não é o da
  produção.

## Consequências

- A crate confere o JWS por conta própria, sobre o `ring`: são poucas centenas
  de linhas, testadas com os exemplos das RFC 7515 e 7520.
- A saída no provedor e o `userinfo` ficam de fora.
- Falta uma conferência à mão com um Keycloak de verdade.
