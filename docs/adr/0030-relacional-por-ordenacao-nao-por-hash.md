# ADR 0030 — `group_by`, `join` e `unique` na GPU por ordenação, não por hash

## Status

Aceito.

## Contexto

O cudf faz `groupby` e `join` principalmente por hash (cuCollections). A
`OpenCL::Compute` tem um `static_map`, mas só para chaves de 32 bits, sem chave
composta e sem nulos. Ela tem, porém, um radix sort **estável** já validado,
que a Fatia 2 usa para ordenação multi-chave com nulos e floats.

## Decisão

Tudo relacional é feito sobre a ordenação (`titan-gpu/src/ops/agrupa.rs` e
`junta.rs`):

- **`group_by`**:
  - ordenar pelas chaves, marcar as fronteiras (nulo forma grupo, NaN = NaN,
    −0.0 = 0.0) e fazer scan para numerar os grupos;
  - reduzir por segmento: soma, média, mín, máx, contagens, `len`, `first` e
    `last`;
  - como a ordenação é estável, a primeira linha do segmento é a primeira
    ocorrência, o que dá `first`/`last` e `maintain_order` sem trabalho extra.
- **`join`** (inner e left, equi, chaves coluna):
  - concatenar as chaves (esquerda antes da direita) e agrupar;
  - dentro de cada grupo, as linhas da esquerda vêm antes das da direita, na
    ordem original, então cada grupo gera seus `L × R` pares sem nenhuma busca;
  - a saída sai na ordem da esquerda, desempatada pela direita, o que satisfaz
    `maintain_order` `left`/`left_right` e o padrão sem ordem; `nulls_equal`
    respeitado.
- **`unique`**: agrupar pelas colunas e escolher a primeira ou a última linha
  (ou só grupos de uma linha); a saída fica em ordem de posição.

## Consequências

- **Determinismo:** a mesma consulta sempre dá a mesma ordem de saída, o que
  facilita testar contra a CPU.
- **Custo:** O(n · passadas), com 2 a 3 passadas de radix por chave. O hash seria
  O(n), mas teria de ser escrito do zero para chaves compostas, nulas e de 64
  bits. Se um caso real pedir, o `static_map` pode virar o caminho rápido para
  uma chave de 32 bits sem nulos.
- **Redução por segmento:** um work-item por grupo. É bom com muitos grupos e
  ruim com poucos grupos enormes; um scan segmentado resolve isso quando medir
  importar.
- **Ficam para a CPU:**
  - joins right, full, semi, anti e asof, com validação ou com chave por
    expressão;
  - `group_by` dinâmico ou rolling;
  - mediana, `n_unique` e demais agregações;
  - chaves de texto.
