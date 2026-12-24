# ADR 0044 — CSS com escopo e o build do cliente para produção

## Status

Aceito (Fase 7, Fatia 3, T141–T142).

## Contexto

O CSS de um componente não pode vazar para outro. O cliente precisa de
cache longo sem servir versão velha, e a CSP tem de continuar sem
`unsafe-inline`. O orçamento da fatia era de 10 KB com gzip para o runtime.
Medido antes de qualquer otimização, o caminho de uma tela dava ~20 KB, e
o `json.js` sozinho 13 KB.

## Decisão

- **CSS com escopo pelo lightningcss** (dependência só do compilador):
  - cada seletor exige a classe do componente (`t-` mais 7 caracteres do
    FNV-1a de `modulo.Nome`) em **todos** os compostos;
  - todo elemento do template, menos o `<head>` e o que vai nele, ganha a
    classe;
  - os filhos passados a outro componente levam a classe de quem os
    escreveu, como no Svelte;
  - aninhamento achatado, prefixos dos navegadores-alvo e minificação;
  - um `estilo.css` para o programa inteiro, cujo `<link>` vai no `<head>`
    de todo documento desenhado por componente.
- **`dist/`:**
  - JS minificado pelo oxc (exports e propriedades ficam);
  - o hash do conteúdo no nome;
  - só o runtime alcançado;
  - `manifesto.json`.
- **Importmap em vez de reescrever os imports:** os arquivos não mudam de
  texto, e o mapa no `<head>` leva cada import ao nome com hash.
  - Sem importmap, ou com ele ignorado, os imports vão aos nomes simples,
    servidos com ETag: mais lento, nunca quebrado.
  - O mapa vale para todos os imports ou para nenhum, então nunca há duas
    instâncias de um módulo.
- **CSP:** a página com importmap responde com `script-src 'self'
  'sha256-...'` daquele bloco exato. O envelope (`application/json`) não
  executa e não precisa.
- **Cache:**
  - nome com hash: `public, max-age=31536000, immutable`;
  - nome simples e `publico/`: `no-cache` com ETag e `304`.
- **`modulepreload`** do fecho de imports de cada tela.
- **Orçamento:**
  - as props de tela e ilha saíram do `json.js` para o `props.js`. Elas vêm
    do próprio servidor e não precisam das mensagens do serde;
  - a codificação foi para o `codifica.js`, que o codegen importa sozinho
    quando o módulo não decodifica.
  - Resultado: tela 5,2 KB com gzip, tela com ilha 6,0 KB.
- **`publico/`** ao lado do `titan.toml`, embutido no binário e servido em
  `/publico/`. Ficam de fora os ocultos e os links simbólicos.

## Consequências

- O binário leva tudo: não há pasta de estáticos para implantar junto.
- O build do `titanc` ficou maior (oxc e lightningcss, ~4 min a frio). O
  projeto gerado não muda de dependências.
- Seletores dentro de `:is()`/`:has()` não ganham a classe (só o composto
  que os contém). `:global()` e `@keyframes` com escopo ficam para quando
  um caso pedir.
- A ilha ainda aponta o `ilha.js` pelo nome simples (o template é compilado
  antes do hash). Custa um `304` por página com ilha.
