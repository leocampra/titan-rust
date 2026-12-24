# ADR 0049 — Sessão num cookie cifrado, CSRF mascarado e a origem conferida

## Status

Aceito (Fase 7, Fatia 5, T160, T161 e T167).

## Contexto

Os formulários da Fatia 5 precisam de duas coisas: guardar estado entre
requisições (o aviso depois de salvar, os erros de um envio que falhou) e
provar que a alteração veio de uma página do próprio site. O servidor
gerado é um binário só, sem Redis nem tabela de sessões, e pode rodar em
mais de uma réplica. O ASVS nível 1 pede um cookie `Secure`, `HttpOnly`,
`SameSite` e com o prefixo `__Host-`, e um anti-CSRF forte.

## Decisão

- **A sessão mora no cookie, cifrada e autenticada.**
  - O conteúdo é o JSON com os valores, o flash, o segredo do CSRF e a hora
    de expirar. A cifra é XChaCha20-Poly1305, com um nonce aleatório de 24
    bytes a cada gravação e o nome do cookie como dado associado.
  - A chave é o SHA-256 de `titan-sessao-v1` + `TITAN_SEGREDO`. O servidor
    não sobe com um segredo de menos de 32 caracteres; sem segredo, a chave
    é aleatória por processo, com aviso.
  - Adulterado, de outra chave, cortado ou expirado, o cookie vale como
    "sem sessão", e a resposta o apaga. Toda falha dá a mesma resposta, e o
    AEAD não tem padding: não há oráculo.
  - Acima de 3800 bytes, 500 com o motivo no log: a sessão guarda ids, não
    dados.
- **O cookie:**
  - `HttpOnly; SameSite=Lax; Path=/`;
  - fora do loopback (`localhost`, `127.0.0.1`, `::1`, `*.localhost`),
    também `Secure` e o nome `__Host-titan_sessao` (T167). Só esse nome é
    lido ali, e o sem prefixo é ignorado: um subdomínio vizinho não planta
    a sua sessão. No loopback, o desenvolvimento roda em HTTP e o nome é
    `titan_sessao`.
- **O ciclo:**
  - o middleware guarda o cookie fechado, e a primeira chamada da
    capability `sessao` o abre;
  - sem mudança, sem `Set-Cookie`, salvo passada a metade da vida
    (`TITAN_SESSAO_MINUTOS`, 120 por padrão);
  - o controlador que falha desfaz o que mudou na sessão, como o banco e o
    estado;
  - a resposta que usou a sessão leva `Cache-Control: private, no-store`
    (T167), se a rota não disse outra coisa.
- **A capability `sessao`:** `le`, `define`, `remove`, `limpa`, `renova`,
  `avisa`, `aviso`, `token_csrf`, `erro` e `enviado`. O efeito `sessao`
  entra no reticulado como o `relogio`, e o componente e o valor inicial o
  recusam.
- **O CSRF:**
  - o segredo de 32 bytes fica na sessão. O token é um pad novo de 32 bytes
    seguido do segredo XOR o pad, em base64: cada página mostra bytes
    diferentes, e a resposta comprimida não vaza o segredo (BREACH). A
    conferência desfaz a máscara e compara em tempo constante;
  - o handler gerado confere antes dos middlewares: todo POST, PUT, PATCH
    e DELETE de `rotas web`; nas `rotas api`, só quando a requisição traz o
    cookie da sessão. O token vem no campo `_csrf` ou no `X-Titan-CSRF`;
  - `sessao.renova()` troca o segredo, e o token de antes deixa de valer
    (o login da F6).
- **A origem** (middleware): uma alteração com `Sec-Fetch-Site:
  cross-site`, ou com um `Origin` `null` ou de outro host que o
  `TITAN_CORS` não libera, é 403 antes da rota. O `Origin` só recusa,
  nunca libera.

## Consequências

- Nada a guardar no servidor, e as réplicas não combinam nada além do
  `TITAN_SEGREDO`.
- Sair apaga o cookie, mas uma cópia capturada antes vale até expirar.
  Revogar no servidor é da F6 (uma versão da sessão no usuário), como no
  Rails e no Flask.
- O `__Host-` exige HTTPS fora do loopback: atrás do proxy de TLS, é o que
  o navegador vê.
- A página que usa a sessão não vai para o cache (nem o do navegador para
  voltar): é o preço de não servir a página de um usuário a outro.
