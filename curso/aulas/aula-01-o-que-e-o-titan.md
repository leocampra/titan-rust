# Aula 01 · O que é o Titan e o que vamos construir

**Módulo 1: A linguagem Titan** · 6 min

**Ao final, o aluno** sabe para que serve o Titan e o que vai ter pronto no fim do curso.

**Deixe pronto antes de gravar:**
- o sistema da última aula no ar, com umas dez ordens cadastradas (o código sai de `curso/conferir.py --entregar`);
- o sistema de finanças aberto em outra aba, como segundo exemplo.

## Abertura

**Tela:** você, na câmera.

> Oi! Neste curso você vai construir um sistema web inteiro: com banco de dados, login, envio de foto, e-mail, painel e testes. E vai colocar no ar. A ferramenta é o Titan, uma linguagem nova, em português, com um framework web junto. Você não precisa saber nada de Titan: a gente começa do zero.

## 1. O sistema que vai ficar pronto

**Tela:** o sistema da assistência técnica. Mostre, sem explicar código: a página de serviços com o orçamento, o login, a lista de ordens, a foto do aparelho, o painel e a página em que o cliente acompanha o conserto.

> Este é o sistema de uma assistência técnica. O cliente deixa o aparelho, a loja abre uma ordem de serviço, tira uma foto e avança a situação: recebida, em conserto, pronta. Quando fica pronta, o cliente recebe um e-mail com o endereço para acompanhar. É um sistema pequeno, mas tem tudo o que um sistema de verdade tem. Trocando os nomes, ele vira o de uma oficina, de um salão ou de uma clínica.

## 2. O que é o Titan

**Tela:** o editor com `src/ordens.titan` aberto, só para verem a cara do código.

> O Titan tem duas partes. A primeira é a linguagem: parece Lua, os nomes são em português, e tem tipos. O compilador confere os tipos antes de o programa rodar, então muito erro aparece na sua tela, e não na do cliente. A segunda parte é o framework web: rotas, páginas, banco, formulários, login.

> O Titan traduz o seu código para Rust e gera um executável só. No servidor você copia um arquivo e roda. Não instala Node, nem Python, nem PHP.

**Tela:** desenho simples: `seu código .titan` → `titan construir` → `um executável` (servidor + páginas + JavaScript + CSS).

## 3. Para quem é, e para quem ainda não é

> Vou ser direto sobre onde ele está. O Titan é novo, a comunidade está começando e não existe uma biblioteca pronta para tudo, como em Laravel ou Django. Em troca, você tem um programa rápido, que gasta pouca memória, com segurança que já vem ligada e tudo em português.

> Para acompanhar, você precisa conhecer o básico de programação em qualquer linguagem: variável, condição, laço e função. E um pouco de HTML. O resto a gente vê aqui.

**Nota para você:** se quiser citar números, use os de `e2e/comparacao/README.md` e leia junto as ressalvas de lá (o servidor estava ocupado, e quem escreveu os quatro programas foi quem faz o Titan).

## 4. O caminho

**Tela:** a lista dos módulos.

> São oito módulos. No primeiro, a linguagem. Do segundo em diante, o sistema: páginas, banco de dados, formulários, login, as partes que mexem sem recarregar, e no fim os testes e a publicação. Cada aula termina com alguma coisa funcionando, e o código de cada uma está na descrição.

## Tarefa

> Pense num sistema pequeno que você faria para alguém que conhece. No fim do curso você vai ter as peças para construir esse também.

## Fechamento

> Na próxima aula a gente instala o Titan e deixa o editor pronto. Até lá!
