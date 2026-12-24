# ADR 0051 — Páginas de erro em HTML e a linha de base de segurança (ASVS nível 1)

## Status

Aceito (Fase 7, Fatia 5, T166 e T167).

## Contexto

Até a T165, todo erro do framework respondia JSON, também ao navegador que
abria um endereço que não existe. O plano pede páginas de erro nas `rotas
web` e uma conferência do framework contra o OWASP ASVS 4.0.3 nível 1,
item por item, com um teste para o que é do framework.

## Decisão

- **A camada das páginas de erro** (`titan_web::erros`, no
  `app_com_erros` que o servidor gerado chama). Quem pede HTML
  (`Accept: text/html`) e recebe um erro (4xx ou 5xx) do framework recebe
  uma página.
  - Fica como está:
    - o erro das `rotas api`, reconhecidas pelo `MatchedPath`, e o caminho
      que não existe debaixo do prefixo de um bloco delas;
    - o corpo que o programa escolheu (`web.json`, `web.resposta`,
      `web.html`, `web.texto`). Um `web.status(404)`, sem corpo, ganha a
      página;
    - o envio do `formulario.js`, que mostra o erro no formulário.
  - A camada fica por fora da sessão, da origem e do limite do corpo (pega
    o 403 e o 413 deles) e por dentro da compressão. Os cabeçalhos da
    resposta original ficam (o cookie, o `Allow`).
- **A página padrão:** HTML simples, sem estilo nem script, sob a CSP
  padrão, com um título por status. A de 5xx mostra só o id da requisição,
  nunca a mensagem.
- **`erro -> f`** nas `rotas web`: `f(status: integer, mensagem: string,
  id: string)` devolve um componente com `visao`.
  - A mensagem chega como frase; o componente que não é o documento
    inteiro ganha a casca, e a página leva o CSS dos componentes.
  - O checker recusa:
    - o `erro` em `rotas api`, dentro de `grupo` ou declarado duas vezes;
    - outra assinatura, `X?` e o componente sem `visao`;
    - a função que usa o banco, a sessão, as variáveis do módulo ou
      espera: a página responde também quando eles falharam.
  - Se a função falhar, o erro vai para o log com o id, e vale a padrão.
- **A linha de base do ASVS** (T167), em `docs/seguranca.md`, com o que o
  framework faz, o que é da aplicação, da implantação, da F6 e da F7. A
  conferência trouxe quatro mudanças:
  - o cookie `__Host-` fora do loopback (V3.4.4, ADR 0049);
  - `Cache-Control: private, no-store` na resposta que usou a sessão
    (V8.2.1);
  - `Content-Disposition: attachment; filename="api.json"` no JSON das
    `rotas api` (V14.4.2, e o download refletido da V12.3.4);
  - o caminho que não existe responde com corpo e `Content-Type` (V14.4.1).
- **A suíte de segurança** (`t167_suite_de_seguranca`): um programa servido
  de verdade confere:
  - o XSS no texto, no atributo, no URL e nas props;
  - o `privado` fora da página, das props, do JSON e do bundle;
  - o CSRF e o `_volta`;
  - a sessão adulterada e a de outro host;
  - os cabeçalhos, o cookie e os métodos;
  - as duas regras de compilação (o GET que escreve e o formulário de
    alteração numa tela).

## Consequências

- O navegador nunca vê o JSON de erro do framework numa página, e a API
  nunca vê HTML.
- Abrir uma URL da API direto no navegador baixa o `api.json` em vez de
  mostrá-lo: o `fetch` e os clientes não mudam.
- Os itens do ASVS que dependem de autenticação, arquivos e e-mail ficam
  para a F6, e a lista diz quais. Dois ficam para a F7: o `cargo audit` no
  build e o `/docs` desligável em produção.
