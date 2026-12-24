# A comparação com Laravel, Django e FastAPI (T196)

## O resultado (22/12/2026)

Pedidos atendidos por segundo **de CPU do programa** (quanto maior, melhor), e
a memória dele no fim da rodada:

| Programa | ler | gravar | página | memória |
|:--|--:|--:|--:|--:|
| **Titan** | 1.450 | 2.146 | 1.462 | 7 MB |
| Django | 384 | 361 | 143 | 150 MB |
| FastAPI | 312 | 261 | 279 | 107 MB |
| Laravel (octane) | 255 | 258 | 163 | 130 MB |
| Laravel (php-server) | 66 | 61 | 57 | 57 MB |

Com a mesma CPU, o Titan atende de 3,8 a 5,9 vezes o que atende o melhor dos
outros em cada cenário, e usa bem menos memória.

O que quem usa sente, com 32 conexões pedindo sem parar: pedidos por segundo
(entre parênteses, a pior e a melhor rodada) e o tempo que 99% dos pedidos não
passam:

| Programa | ler | p99 | gravar | p99 | página | p99 |
|:--|--:|--:|--:|--:|--:|--:|
| **Titan** | 1.228 (915–1.278) | 56 ms | 1.805 (1.796–2.006) | 42 ms | 1.392 (1.287–1.426) | 46 ms |
| Django | 363 (356–407) | 162 ms | 329 (317–378) | 165 ms | 138 (135–154) | 358 ms |
| FastAPI | 298 (291–304) | 210 ms | 250 (232–267) | 318 ms | 272 (269–310) | 201 ms |
| Laravel (octane) | 216 (207–248) | 248 ms | 217 (208–259) | 252 ms | 149 (144–175) | 308 ms |
| Laravel (php-server) | 46 (44–51) | 960 ms | 46 (46–51) | 948 ms | 43 (41–48) | 935 ms |

O `php-server` sobe o Laravel e abre uma conexão com o banco a cada pedido, que
é o jeito clássico do PHP. O Octane é a saída do próprio Laravel para isso.

**O servidor não estava parado.** Outros serviços dele (um que renderiza vídeo,
sobretudo) dividiram os núcleos com a medida, e em alguns momentos ocuparam a
máquina quase inteira. Por isso a primeira tabela conta a CPU que cada programa
gastou, e não o relógio: ali, as três rodadas de cada um ficaram a até 12% da
mediana. Os números da segunda são menores do que seriam numa máquina livre,
para todos.

Versões: Postgres 18, Django 6.1.4 (gunicorn 27.0.1), FastAPI 0.168.4 (SQLModel
0.0.51, uvicorn 0.58.0), Laravel 13.49 (Octane 2.28, FrankenPHP 1.14.2, PHP
8.4.29).

## O que se mede

A mesma API, com o mesmo Postgres 18, as mesmas tabelas e os mesmos 2.000
produtos:

| Cenário | O que faz |
|:--|:--|
| ler | `GET /api/produtos?c=casa`: 20 produtos e o total da categoria, em JSON (duas consultas) |
| gravar | `POST /api/pedidos`: confere o corpo, busca o produto e grava o pedido numa transação |
| página | `GET /produtos?c=casa`: uma tabela HTML de 50 produtos, com escape |

O `mede.py` confere, antes de medir, que as quatro respondem os mesmos dados,
recusam o pedido inválido e escapam o nome dos produtos.

Cada programa roda sozinho, preso a **um núcleo**. O Postgres tem dois, e quem
gera a carga (o `oha`, com 32 conexões), o quarto. São rodadas intercaladas, e
vale a mediana.

## Como cada um é servido

Pela documentação de cada um para produção:

| Programa | Servidor |
|:--|:--|
| Titan | o executável do `titan construir`, na imagem do `titan gerar implantacao` |
| FastAPI | `fastapi run --workers 1`, com o SQLModel e funções `def`, como no tutorial |
| Django | `gunicorn` com 3 processos, `DEBUG` desligado e `CONN_MAX_AGE` de 60 s |
| Laravel (php-server) | `frankenphp php-server`, com `php artisan optimize` e OPcache |
| Laravel (octane) | o mesmo, com o Octane: o programa fica carregado entre as requisições |

A sessão do Laravel vai no cookie, e não no banco, que é o padrão dele: com o
padrão, cada visita sem cookie gravaria uma linha.

## O que isto não mede

- **Um programa de verdade.** São três rotas pequenas. Quanto mais a consulta
  demora, menos o framework pesa: numa página com 50 ms de banco, os quatro
  ficam parecidos.
- **O melhor de cada um.** O FastAPI com `async` e `asyncpg`, o Django com
  menos middlewares ou o Postgres com um pool externo dariam outros números.
- **Um olhar de fora.** Quem escreveu os quatro programas foi quem faz o Titan.
  O código está aqui para quem conhece melhor os outros corrigir.
- **Outra máquina.** É um i5 de 2012 com outros serviços no ar. A ordem de
  grandeza vale; a diferença de 10%, não.
- **O que mais pesa na escolha:** as bibliotecas, a comunidade e a gente que
  sabe usar. Nisso os três estão anos à frente.

## Rodar de novo

```sh
e2e/comparacao/rodar.sh                        # 3 rodadas de 8 s por cenário
RODADAS=5 SEGUNDOS=15 e2e/comparacao/rodar.sh
```

O resultado bruto fica em `resultado.json`.
