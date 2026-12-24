# ADR 0062 — Os geradores escrevem código comum, tudo ou nada

## Status

Aceito (Fase 7, Fatia 7, T190).

## Contexto

Um gerador que deixa o projeto pela metade custa mais do que economiza. E um
cadastro gerado é o lugar em que mais se esquece de quem é cada registro.

## Decisão

- **O que sai é do projeto.** São arquivos Titan e HTML como os que se
  escreveriam à mão, com a migração e os testes. Não há marca nem arquivo "não
  edite", e nada é sobrescrito.
- **Tudo ou nada.** O gerador só mexe num projeto que compila e está com as
  migrações em dia. Depois de escrever, ele confere o programa inteiro e, se
  não compila, desfaz tudo.
- **`dono:contas.Usuario` faz cada registro ser de quem o criou:**
  - toda consulta começa pelo dono, e o registro alheio dá 404;
  - uma relação só oferece, e só aceita, os registros da mesma pessoa;
  - o que o dono não tem como proteger é recusado: o `unico` entre todas as
    pessoas, a lista com o nome de todas elas, e a relação para um modelo com
    dono num recurso sem dono.
- **Sem dono, o gerador avisa** que qualquer visitante lê e altera.

## Consequências

- O gerador não muda um módulo que já existe: um campo novo se acrescenta à
  mão, e o compilador aponta o que falta.
- O plural é por regra. O que ela errar se diz com `--modulo`.
