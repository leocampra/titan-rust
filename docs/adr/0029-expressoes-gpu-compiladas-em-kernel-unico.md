# ADR 0029 — Expressões da GPU compiladas num kernel único, com a semântica do Polars

## Status

Aceito.

## Contexto

A Fatia 2 da Fase 6 leva para a GPU filtros, seleções por linha,
`with_columns`, slice e sort. No cudf, cada operação é um kernel pré-compilado
(`cudf::binary_operation`, `cudf::cast`…), e uma expressão como `(a + b) * 2 >
c` vira vários kernels e colunas intermediárias. O OpenCL compila em tempo de
execução, e a `OpenCL::Compute` já tem um cache de programas por hash da fonte
(`program_cache`), então gerar código por expressão é barato depois da primeira
vez.

## Decisão

- **Um kernel por `select`/`with_columns`/`filter`** (`titan-gpu/src/expr.rs`).
  O kernel é gerado da árvore de expressões, lê cada coluna de entrada uma vez e
  grava todas as saídas: fusão, sem colunas intermediárias. Cada work-item
  processa 8 linhas, para montar o byte da máscara de validade sem corrida.
- **O tipo de cada nó vem do Polars** (`AExpr::to_dtype`), não de regras
  nossas. O Polars já insere os `cast` de coerção; comparação entre tipos
  diferentes sem `cast` é recusada.
- **Semântica do Polars, conferida no código do fork**, não suposta:
  - `+ - *` em inteiros com wrap;
  - `/` da API Rust (`RustDivide`) é floor em inteiros (o `Div` da Series) e
    divisão comum em float;
  - `//` e `%` arredondam para baixo (sinal do divisor), e divisor zero vira
    nulo;
  - comparações de float por ordem total: NaN igual a NaN e maior que tudo;
  - `&`/`|` com lógica de Kleene em booleanos;
  - texto comparado byte a byte.
- **`cast` estrito com overflow não vira erro na GPU.** O kernel marca uma flag,
  a execução devolve `NaoSuportado`, e a consulta roda na CPU, que produz o erro
  exato do Polars. Não estrito vira nulo, e `Overflowing` faz wrap.
- **Ordenação estável multi-chave** com o radix de 32 bits da `OpenCL::Compute`:
  - várias passadas, chaves de 64 bits em duas metades e uma passada de nulos;
  - transformação que preserva a ordem (bit de sinal; IEEE com NaN canônico e
    −0.0 = 0.0).
- O filtro `DynamicPred` que o top-k insere é ignorado: ele só poda scans.

## Consequências

- Expressões novas custam uma compilação no primeiro uso; o cache em disco
  (ADR 0028) faz isso uma vez por máquina.
- Floats batem com a CPU dentro de tolerância. Em `f32`, a divisão por escalar do
  Polars (multiplicação pelo recíproco) difere em até 1 ulp da divisão do kernel.
- `floor_div` exige a feature `round_series` do Polars até na CPU; os testes a
  ligam só nas dev-dependencies.
- Funções fora da lista (strings além de igualdade/ordem, datas, janelas…)
  mandam a consulta para a CPU. Cada uma entra quando houver uso.
