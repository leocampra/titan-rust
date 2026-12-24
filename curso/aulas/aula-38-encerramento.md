# Aula 38 · O que você construiu, e o próximo sistema

**Módulo 8: Qualidade e produção** · 6 min

**Ao final, o aluno** revê o que aprendeu e escolhe o próprio projeto.

**Deixe pronto antes de gravar:** o sistema da assistência no ar e o de finanças (`examples/web/financas`) aberto em outra aba.

## Abertura

**Tela:** você, na câmera.

> Na primeira aula você não sabia o que era um arquivo `.titan`. Olha o que está no ar agora.

## 1. O que está de pé

**Tela:** passe pelo sistema, uma frase para cada parte.

> Site público com os serviços. Cadastro com regras. Contas, com cada loja no seu canto. Foto guardada com segurança. O cliente acompanha pelo celular e recebe um e-mail. Painel, API com documentação, testes, e publicação sem sair do ar.

> E o tamanho? Poucos arquivos, e você sabe o que tem em cada um.

## 2. A mesma receita em outro lugar

**Tela:** esta tabela.

| Neste curso | Numa clínica | Num salão | Numa imobiliária |
|:--|:--|:--|:--|
| Cliente | Paciente | Cliente | Interessado |
| Ordem | Consulta | Horário | Visita |
| Situação | marcada, feita, faltou | marcado, feito | nova, em conversa, fechada |
| Foto do aparelho | exame | corte | imóvel |

> Mude os nomes e as regras. A estrutura é a mesma.

## 3. Um segundo exemplo, maior

**Tela:** o sistema de finanças: gastos, recibo, painel. Depois a pasta `examples/web/financas`.

> Este é um sistema de finanças pessoais, feito com o mesmo framework. O código inteiro vem no pacote do Titan. Depois deste curso, você consegue ler.

> Leia nesta ordem: `app.titan`, para ver as rotas; `gastos.titan`, que começou pelo gerador; e `painel.titan`, o maior deles.

## 4. O que não coube aqui

> O Titan também faz: a área de administração pronta, com uma linha nas rotas; o sistema em mais de um idioma; entrar com a conta de um provedor; e arquivos num serviço S3. Está tudo na documentação do pacote.

## 5. O combinado

> O Titan é novo. Você vai achar coisa faltando, e talvez algum defeito. Quando achar, conte: com o arquivo, o comando e a mensagem que apareceu. É assim que ele melhora.

## Tarefa

> Pegue o sistema que você pensou na primeira aula. Escreva no papel os modelos, as situações e as telas. Depois: `titan novo`.

## Fechamento

> Obrigado por ter vindo até aqui. Agora é a sua vez de construir.
