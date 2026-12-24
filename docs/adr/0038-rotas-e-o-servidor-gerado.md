# ADR 0038 — `rotas` como declaração e o servidor gerado

## Status

Aceito (Fase 7, Fatia 2, T127–T130).

## Contexto

O Titan Web junta o roteamento declarativo do Laravel e do Django à
tipagem de ponta a ponta do FastAPI. O FastAPI tira do tipo de cada
parâmetro de onde ele vem; o Laravel tem `Route::resource`; o Django tem
middlewares em camadas. A F2 precisava disso sem anotação nova em função
nenhuma, e sem que o controlador soubesse que existe HTTP.

## Decisão

- **Declaração `rotas web|api ["/prefixo"] [com mw, ...] ... end`**, só no
  módulo principal, com três itens: rota (`get "/x/{id}" -> mod.f`), grupo
  (prefixo e middlewares, aninhável) e `recurso "/x" -> modulo` com
  `apenas`/`exceto`. Nenhuma palavra nova reservada: todas valem só dentro
  da declaração. O caminho é conferido já na sintaxe.
- **Um programa com `rotas` não declara `main`**: o servidor gerado é o
  ponto de entrada (`./app`, `./app servir`, `./app rotas`,
  `./app openapi`).
- **A origem de cada parâmetro sai do tipo, como no FastAPI:**
  - nome igual a um `{param}` do caminho → caminho (`integer` ou
    `string`);
  - `web.Requisicao` → a requisição;
  - record em `post`/`put`/`patch` → o corpo JSON; em `get`/`delete`, a
    query campo a campo (com `padrao`);
  - escalar ou `T?` → a query.
- **O retorno também:** nada → 204; `web.Resposta` → como veio; `T?` →
  404 no `nil`; `string` em `rotas web` → HTML; o resto → JSON. O `cria`
  de um recurso responde 201.
- **Erros com status certo e todos os campos de uma vez:** 400 (JSON
  inválido), 404 (caminho que não converte), 413 (corpo acima de 2 MiB) e
  422 (query e regras de validação do record, ADR 0035). Um middleware
  tem a assinatura `(web.Requisicao): web.Resposta?`: `nil` segue,
  resposta encerra.
- **Uma requisição que falha não derruba o servidor.** O
  `titan_runtime::abortar` tem modo servidor: sobe como panic com a
  mensagem, que o handler apanha. A resposta é 500 com um id; o log JSON
  guarda a causa com o mesmo id.
- **Estado (ADR 0037):** o controlador com o efeito `estado` roda sob um
  `tokio::Mutex`, sobre uma cópia; se falhar, o estado volta ao de antes da
  requisição. Os outros não passam pelo lock.
- **Runtime `titan-web`** (axum 0.8, tokio, tower-http 0.6), com os
  middlewares padrão: `X-Request-Id`, log JSON, cabeçalhos de segurança
  (CSP `default-src 'self'`), CORS só com `TITAN_CORS`, gzip, limite do
  corpo e `/saude` (desde o [ADR 0064](0064-saude-prontidao-e-implantacao.md),
  `/_titan/saude`). As dependências entram no `Cargo.toml` gerado só
  quando o programa tem `rotas`.
- **Recurso em `rotas web`:** `atualiza` e `remove` usam PUT e DELETE,
  como na API. A troca de método por campo oculto, para formulário HTML,
  fica para a F4.

## Consequências

- O controlador é uma função Titan comum, testável sem servidor.
- O checker conhece a tabela inteira: conflitos, caminhos reservados,
  ações que faltam e assinaturas erradas são erros de compilação, com o
  que fazer.
- O alvo JS recusa `import web` e programas com `rotas` (a F3 traz as
  telas para o cliente).
- Limite conhecido: variante de enum de outro módulo ainda não se escreve
  `modulo.Variante` (o exemplo usa uma função construtora); fica para uma
  tarefa da linguagem.
