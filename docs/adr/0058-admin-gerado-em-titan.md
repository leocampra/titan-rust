# ADR 0058 — O admin é código Titan gerado na compilação

## Status

Aceito (Fase 7, Fatia 6, T182, T183 e T186).

## Contexto

O admin do Django é o motivo de muita gente escolhê-lo. Ele funciona por
inspeção dos modelos em tempo de execução. O Titan não tem reflexão, e um
painel com acesso a tudo é o pior lugar para um caminho paralelo, fora das
regras do resto do programa.

## Decisão

- **`admin "/admin" -> contas.e_admin`** em `rotas web`, com
  `e_admin(u: Usuario): boolean`. O caminho e quem entra ficam na mesma linha.
- **O compilador troca a linha por um módulo Titan comum** (`titan_admin`), com
  templates comuns, e o módulo passa pelo mesmo checker, formulário, CSRF e
  transação de todo código. Ele fica em `build/<nome>/titan_admin/`, à vista.
- **A lista** tem busca, filtros e ordem num formulário GET só; **a edição** usa
  os campos e as regras do modelo; **a exclusão** pede confirmação e se recusa
  enquanto outro registro aponta para o que sairia.
- **O `privado` não aparece**, e o modelo com um `privado` obrigatório não se
  cria por ali.
- **O navegador não recebe JavaScript do admin:** o módulo diria a qualquer um
  os campos de tudo.
- **A busca** usa o `coluna.procura(texto)` (T186): contém, sem ligar para
  maiúsculas nem acentos. Cada letra vira a classe das suas variantes
  (`[aAáÁ...]`), no `GLOB`, no `~` e no `REGEXP_LIKE`: o resultado é o mesmo
  nos três bancos, sem depender da colação.

## Consequências

- O que o admin pediu ficou na linguagem, para todo mundo: `selected` e
  `checked` com expressão, enum na query, `procura`.
- Quem quer mudar uma tela do admin escreve a sua: o gerado não se edita.
- Cada modelo a mais soma ao tempo de compilação e ao binário.
- Não há registro de quem mudou o quê. Quem precisa dele o escreve na camada
  do programa.
