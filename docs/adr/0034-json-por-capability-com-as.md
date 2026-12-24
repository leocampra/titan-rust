# ADR 0034 — JSON pela capability `json`, com o tipo de destino dado por `as`

## Status

Aceito (Fase 7, T117).

## Contexto

Uma API do Titan Web recebe e devolve JSON. O FastAPI faz isso a partir dos
tipos declarados (Pydantic); o Laravel, a partir de arrays. O Titan já tem
tipos nominais (record, enum, `T?`, array, map) que mapeiam um a um para os
tipos Rust. O `serde` faz o trabalho pesado, desde que as `derive` estejam no
lugar e o tipo de destino da leitura seja conhecido.

## Decisão

- **Capability `json`** (crate `titan-json`), com duas funções:
  - `json.codifica(x)` é genérica e pura, e devolve `string`;
  - `json.decodifica(s) as T` é falível (ADR 0033), e o **`as` diz o tipo de
    destino**. O Titan não tem sintaxe de genéricos, e o `as` já quer dizer
    "este valor é um `T`" (o cast da T70). Por isso o checker trata
    `json.decodifica(...) as T` como uma forma só (`check_json`). Sem o `as`,
    a mensagem pede o tipo.
- **Tipos aceitos:** primitivos, `T?`, array, map com chave `string` ou
  `integer`, record e enum, recursivamente. Os outros são recusados na
  compilação, com o motivo: `value`, tipo opaco, função, e map com outra
  chave.
- **Rust gerado:**
  - `Serialize`/`Deserialize` entram nas `derive` só quando o programa chama
    `json.*`, e então em todos os módulos, porque um record de um módulo pode
    ser codificado em outro;
  - o `serde` vem reexportado por `titan_json` (com
    `#[serde(crate = "titan_json::serde")]`), então o `Cargo.toml` gerado não
    precisa citá-lo;
  - um campo renomeado no Rust (`self` → `self_titan`) volta ao nome do Titan
    com `#[serde(rename)]`.
- **Formato:**
  - `nil` ↔ `null`;
  - enum com etiqueta adjacente: `{"tipo": "Circulo", "dados": 1.5}`;
  - as chaves saem em ordem alfabética. O valor passa por `serde_json::Value`
    antes de virar texto, então o mesmo valor dá sempre o mesmo texto, apesar
    dos `HashMap`.
- **Erros** em português, com o caminho do campo e índices a partir de 1:
  `json.decodifica: no campo 'itens[2].preco': esperava float, veio a string "caro".`
  JSON malformado diz linha e coluna.

## Consequências

- Uma mudança no tipo muda o formato JSON, sem um esquema separado para
  manter. O preço é que renomear um campo do Titan também muda o contrato da
  API.
- Um programa que não chama `json.*` gera o Rust de antes, byte a byte, sem
  `derive` a mais nem tempo de compilação do `serde`.
- `padrao` (ADR 0035) vira `#[serde(default = ...)]`: um campo ausente no
  JSON recebe o valor padrão, e um `null` explícito continua `nil`.
- O programa de teste da T117 revelou três bugs antigos do checker, que foram
  corrigidos:
  - `itens: {Item}` podia ser resolvido antes de `Item`, porque a ordem
    topológica só seguia um campo `Item` direto e percorria um `HashMap`;
  - um campo de record recursivo por composto (`n.filhos[1].valor`) era
    inacessível;
  - `obs = nil` num campo `string?` do literal de record era recusado.
