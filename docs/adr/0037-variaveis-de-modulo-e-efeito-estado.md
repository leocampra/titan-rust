# ADR 0037 — Variáveis de módulo e o efeito `estado`

## Status

Aceito (Fase 7, Fatia 2, T126).

## Contexto

Um servidor precisa de estado que dure entre requisições: um contador, um
cache, a lista em memória de um exemplo. Até a F2 o Titan só tinha locais,
e o checker recusava `local` no topo do arquivo. Duas formas eram óbvias e
ruins:

- uma `static` global com `Mutex` no Rust gerado, que espalharia locks por
  todo o código e seria invisível para o JS;
- passar o estado como parâmetro à mão, que empurraria o problema para cada
  controlador.

## Decisão

- **`local nome: T = exp` no topo** declara uma variável **privada ao
  módulo**. O valor inicial é tipado como o de uma local, depois das
  assinaturas (ele pode chamar uma função declarada adiante), e não pode ter
  efeito nenhum: nem falível, nem assíncrono, nem estado.
- **Efeito `estado`**, inferido pelo mesmo grafo de chamadas do
  `assincrono` e do `falivel` (ADR 0033), inclusive entre módulos. Uma
  função que lê ou escreve uma variável de módulo, ou chama quem o faz, usa
  o estado.
- **No Rust:**
  - cada módulo ganha um `struct EstadoDoModulo` com `novo()`;
  - a raiz ganha `Estado`, com um campo por módulo;
  - quem usa o estado recebe `estado_titan: &mut crate::Estado` como
    **último** parâmetro, porque os argumentos são avaliados antes;
  - o `main` cria o estado; o servidor (ADR 0038) o guarda sob um lock.
- **No JS:** `let $e_<nome>` no fim do módulo, com a mesma semântica.
- **Empréstimo × leitura.** O `&mut crate::Estado` não pode conviver com
  outro empréstimo da mesma variável na mesma expressão. A primeira regra
  recusava qualquer leitura misturada com uma chamada que usa o estado, e o
  primeiro programa de teste caiu nela. Ficou assim:
  - nos comandos que chamam quem usa o estado, a variável de módulo é
    **lida como cópia**, tirada no ponto da leitura, nos dois alvos;
  - recusado, com mensagem, só o que não tem cópia possível: emprestar a
    variável (argumento composto, que vai por referência, ou receptor de
    método) na mesma expressão de uma chamada com estado, e o índice de um
    lugar dentro dela que chama quem usa o estado.
- Opcional de módulo não estreita no `if x ~= nil` (outra função pode
  mudá-lo no meio); a mensagem pede uma local.

## Consequências

- Programas sem variável de módulo geram exatamente o Rust de antes.
- O estado é explícito na assinatura gerada, e o servidor sabe, por rota,
  quais controladores precisam do lock: os outros não passam por ele.
- Uma cópia por leitura nos comandos com chamada com estado. O custo é
  visível e local; quem precisar evitá-lo lê para uma local antes.
- Restaurar o estado depois de um erro (ADR 0038) é possível porque ele é
  um valor só, clonável.
