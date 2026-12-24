# Finanças pessoais

O sistema que fecha o plano do Titan Web (T198): um site de verdade, escrito
só com o que o framework oferece. Quem usa cadastra os ganhos e os gastos, com a
foto do recibo, e vê num painel onde mais gasta e com que frequência.

## Rodar

```sh
cd examples/web/financas
export TITAN_BANCO_URL=sqlite:financas.db TITAN_SMTP_URL=log: TITAN_ARQUIVOS=disco:arquivos
titan construir && ./financas migracao aplicar
titan servir            # http://127.0.0.1:8000
titan testar            # os testes, em Titan
```

Com `TITAN_SMTP_URL=log:`, os e-mails (a confirmação da conta, a senha nova)
aparecem no terminal. Para Postgres ou MySQL, só muda o `TITAN_BANCO_URL`.

## O que ele faz

- **Contas:** cada pessoa só vê o que é dela. O registro de outra responde 404.
- **Gastos com recibo:** imagem ou PDF, guardado fora do banco e entregue só ao
  dono.
- **A categoria sozinha:** quem deixa a categoria em branco recebe uma, nesta
  ordem: a do último gasto no mesmo lugar; a que tem uma palavra-chave no lugar
  ou na descrição. Acento e maiúscula não contam. Quem corrige uma vez ensina
  a próxima.
- **O painel:** o saldo do mês, onde mais se gasta e quantas vezes, por
  categoria ou por lugar, os dias da semana e os seis últimos meses. Os gráficos
  são HTML e CSS, com a tabela dos mesmos números ao lado.
- **A planilha:** os gastos do filtro em CSV, que o Excel abre em português.

## Onde está cada coisa

| Arquivo | O que tem | Veio de |
|:--|:--|:--|
| `src/app.titan` | as rotas e os e-mails da fila | `titan novo` |
| `src/contas.titan` | entrar, cadastrar, trocar a senha | `titan gerar autenticacao` |
| `src/gastos.titan` | os gastos, o recibo, a categoria sozinha, a planilha | `titan gerar recurso`, e o resto à mão |
| `src/ganhos.titan`, `src/categorias.titan` | os outros cadastros | `titan gerar recurso` |
| `src/painel.titan` | as contas do painel (`monta`) e a tela | à mão |
| `testes/` | um arquivo por módulo | os geradores, e o resto à mão |
| `Dockerfile`, `stack.yml` | a implantação no Swarm | `titan gerar implantacao --banco postgres` |

No navegador, com os três bancos: `e2e/financas/rodar.sh`. Para pôr no ar na
homologação: `e2e/financas/publica.sh`.
