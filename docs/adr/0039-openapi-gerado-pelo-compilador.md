# ADR 0039 — OpenAPI 3.1 gerado pelo compilador, e `/docs` próprio

## Status

Aceito (Fase 7, Fatia 2, T131).

## Contexto

A documentação automática é o que mais se elogia no FastAPI, que monta o
OpenAPI em tempo de execução, por reflexão. O Titan já tem, na compilação,
tudo o que o documento precisa: a tabela de rotas checada (ADR 0038), os
records, os enums e as regras de validação (ADR 0035).

## Decisão

- **O `titanc` gera o documento** (`codegen/openapi.rs`) e o embute no
  binário como texto. Ele sai em `/openapi.json` e em `./app openapi`. Só
  as `rotas api` entram; sem nenhuma, nem a rota nem o comando existem.
- **Schemas no formato do `titan-json` (ADR 0034):**
  - integer `int64`, float `double`;
  - `T?` como `type: [T, "null"]`, ou `anyOf` com `null` sobre um `$ref`;
  - record com `required` (fora os opcionais e os com `padrao`);
  - enum como `oneOf` de `{"tipo": const, "dados": ...}`;
  - map com chave integer com `propertyNames` numérico.
  - **Sem** `additionalProperties: false`: o serde do servidor ignora campo
    desconhecido, e o documento não promete mais do que ele faz.
- **Regras em JSON Schema:** `tamanho` vira `min/maxLength`,
  `min/maxItems` ou `min/maxProperties`; `minimo`/`maximo` viram
  `minimum`/`maximum`; `formato` vira `format` (`email`, `uri`) ou
  `pattern` ancorado; `um_de` vira `enum`; `padrao` vira `default`.
- **Respostas** de acordo com o handler gerado: 200/201/204, `text/html`,
  `default` para `web.Resposta`, e 400, 404, 422 e 500 só quando podem
  acontecer, todas de `components/responses`.
- **`/docs` é uma página própria** do `titan-web` (HTML, JS e CSS em
  arquivos, servidos de `/docs/...`): lista as operações a partir do
  `/openapi.json` e tem um formulário "Experimentar". Sem CDN e sem nada
  inline, então cabe na CSP `default-src 'self'`.

## Alternativas descartadas

- **Swagger UI ou Redoc por CDN:** exigiria afrouxar a CSP padrão e
  dependeria de rede externa; empacotá-los traria centenas de KB de JS de
  terceiros para o binário.
- **Gerar o documento em tempo de execução:** o binário teria de carregar
  a descrição dos tipos; na compilação ela é de graça.

## Consequências

- O documento é validado pelo `openapi-spec-validator` (3.1) nos testes
  manuais, e um snapshot (`tests/snapshots/t131_openapi_notas.json`)
  impede mudança despercebida.
- Clientes podem ser gerados a partir do `/openapi.json` por qualquer
  ferramenta OpenAPI 3.1.
