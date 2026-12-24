# Aula 36 · Do SQLite para o Postgres

**Módulo 8: Qualidade e produção** · 7 min · pasta `~/curso/assistencia`

**Ao final, o aluno** roda o mesmo sistema num Postgres e sabe quando vale a pena.

**Deixe pronto antes de gravar:** o Docker instalado e funcionando; `source ambiente.sh` no terminal; o `titan servir` parado.

## Abertura

> O SQLite aguenta mais do que dizem, e para muita loja ele basta. Mas se você quer duas cópias do sistema no ar ao mesmo tempo, para nunca parar, precisa de um banco à parte. Vamos de Postgres.

## 1. Avisar o projeto

**Tela:** `titan.toml`.

```diff titan.toml
 [web]
+bancos = ["sqlite", "postgres"]
```

> O executável leva só o que você pede. Agora ele sabe falar com os dois.

## 2. Um Postgres na sua máquina

<!-- pula -->
```sh
docker run -d --name banco -p 5433:5432 -e POSTGRES_PASSWORD=dev -e POSTGRES_DB=assistencia postgres:18-alpine
export TITAN_BANCO_URL=postgres://postgres:dev@localhost:5433/assistencia
titan servir
```

**Tela:** o segundo terminal.

<!-- pula -->
```sh
source ambiente.sh
export TITAN_BANCO_URL=postgres://postgres:dev@localhost:5433/assistencia
./assistencia semear
```

**Tela:** o navegador: entre, abra uma ordem, avance.

> Mudou uma variável. As migrações são as mesmas, e ele criou as tabelas no Postgres ao subir. As páginas são as mesmas.

> Os dados que estavam no SQLite não vêm junto. Se o seu sistema já tem gente usando, a cópia é um passo à parte, e se planeja.

## 3. O mesmo SQL?

```sh
titan migracao sql 2 --banco postgres
```
```saida
CREATE TABLE
```

> É aqui que se confere o que vai rodar no banco de verdade.

## 4. Qual usar

**Tela:** esta tabela.

| | SQLite | Postgres |
|:--|:--|:--|
| Instalar | nada | um serviço à parte |
| Cópias do sistema no ar | uma | várias |
| Cópia de segurança | um arquivo (com o `.backup` do `sqlite3`) | `pg_dump` |
| Comece por | aqui | quando precisar |

**Tela:** encerre o Postgres de teste.

<!-- pula -->
```sh
docker rm -f banco
```

## Erro de propósito

**Tela:** aponte para um banco que o projeto não conhece.

```sh
titan construir
```
<!-- falha -->
```sh
TITAN_BANCO_URL=mysql://root@localhost/x ./assistencia migracao estado
```
```saida
o banco 'mysql' não entrou neste build: acrescente "mysql" em `bancos`
```

> O que falta e onde acrescentar.

## Tarefa

> Rode os testes de novo, com `titan testar`. Em que banco eles rodam?

**Resposta, para você:** sempre no SQLite, um para cada teste, mesmo num projeto com Postgres.

## Fechamento

> Está tudo pronto para sair da sua máquina. Na próxima, no ar.
