# ADR 0063 — O editor analisa o programa inteiro

## Status

Aceito (Fase 7, Fatia 7, T191 e T192). Amplia o
[ADR 0018](0018-titanc-lib-lsp-reusa-pipeline.md).

## Contexto

O servidor de linguagem analisava um arquivo por vez, e um módulo que importa
outro aparecia errado. O compilador, por sua vez, para no primeiro arquivo que
não lê, e no editor esse arquivo é justamente o que se está escrevendo.

## Decisão

- **A análise parte do `titan.toml`** e confere o programa todo, com o texto
  aberto no editor por cima do que está no disco.
- **Um arquivo que não se lê não derruba os outros:** o programa segue com o
  último texto dele que se lia, e só o erro de sintaxe aparece.
- **As conferências são as do compilador**, chamadas pela mesma função. O
  editor não aponta um erro que o build não daria.
- **O erro sai no arquivo dele, mesmo fechado:** renomear um campo do `modelo`
  mostra o erro no template que o usa.
- **O completar parte do texto**, e não da árvore: na hora de completar, o
  arquivo quase nunca se lê. A análise roda com um nome no lugar do que falta.

## Consequências

- São 34 ms por mudança na loja, porque tudo é conferido de novo. Num projeto
  dez vezes maior isso vai aparecer, e aí será preciso guardar o que não mudou.
- O checker deixou de copiar todos os nomes do arquivo a cada bloco, e o build
  também ganhou com isso.
