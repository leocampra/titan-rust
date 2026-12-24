# ADR 0027 — Toolchain fixado em Rust 1.99.0 e Polars por fork local

## Status

Aceito.

## Contexto

O `titan-data` vai crescer até unir o que o Pandas e o NumPy oferecem, e parte
desse crescimento é rodar consultas na GPU via OpenCL (Fase 6). O Polars em
Rust não tem caminho de GPU: no Polars Python, a GPU é o `cudf_polars`, que
recebe o plano já otimizado depois do `collect`. O ponto de encaixe equivalente
em Rust é o `LazyFrame::_collect_post_opt`, mais a troca de subárvore do plano
por um `AnonymousScan`. As duas coisas exigem acompanhar o Polars de perto e, se
preciso, ajustá-lo. Por isso o backend passa a ser o **fork** do Polars clonado
ao lado deste repositório (`../polars`, versão 0.55.1), e não mais o `polars
0.51` do crates.io.

A troca encontrou três obstáculos:

1. **Versão do compilador.** Com o rustc 1.93, a resolução de dependências do
   fork falha (`sysinfo@0.39.6 requires rustc 1.95`). O fork fixa um nightly
   próprio (`nightly-2026-09-01`), mas o código compila no estável 1.99.0.
2. **Patch do `hashbrown`.** O fork chama `HashTable::prefetch_insert` e
   `prefetch_get`, que só existem no `hashbrown` do pola-rs. O workspace do
   Polars troca a crate por um `[patch.crates-io]`, que o Cargo ignora quando o
   Polars é usado como dependência de outro workspace.
3. **Projeto gerado fora do repositório.** O `titanc` gera um projeto Cargo por
   programa, com `[workspace]` próprio e em qualquer diretório (`--out`). Assim,
   nem o `rust-toolchain.toml` nem o `[patch]` da raiz chegam até ele.

## Decisão

- **`rust-toolchain.toml` na raiz com `channel = "1.99.0"`**: um estável fixo,
  e não o nightly do fork, para que o build não dependa de recursos instáveis.
- **`titan-data` depende do fork por caminho:** `polars = { path =
  "../../../polars/crates/polars", features = ["lazy", "csv"] }`. Por enquanto
  o fork é dependência sem patches nossos: o gancho `_collect_post_opt` já
  existe nele.
- **O `[patch.crates-io]` do `hashbrown` é repetido no `Cargo.toml` da raiz**,
  com o mesmo `rev` usado pelo Polars.
- **O `titanc` leva as duas coisas ao projeto gerado** (`driver.rs`):
  - grava uma cópia do `rust-toolchain.toml` em todo projeto;
  - quando há `import data`, acrescenta ao `Cargo.toml` gerado a seção
    `[patch.crates-io]` lida da raiz.

  As duas cópias saem de `include_str!` dos arquivos da raiz, então existe uma
  única fonte para a versão e para o `rev`.

## Consequências

- **Custo de build, medido de novo** (risco 1 do ADR 0015). Medição em
  2026-10-13, build frio de `examples/dados.titan` em release, na mesma máquina:

  | | Polars 0.51 + rustc 1.93 | fork 0.55.1 + rustc 1.99 |
  |---|---|---|
  | tempo | 4m58s | 4m40s |
  | `build/dados/target/` | 905 MB | 1,2 GB |
  | executável | 29,2 MB | 34,6 MB |

  A saída do programa é idêntica byte a byte. Os números do README (~2min,
  ~3GB) vinham de uma medição anterior, feita em outras condições.
- **Quebra de API 0.51 → 0.55 encontrada:** só uma, `Column::mean_reduce` passou a
  devolver `Result`. O erro é traduzido para português como nas outras
  agregações, e o contrato `data.*` do ADR 0015 não muda.
- **Lint novo do rustc 1.99:** o `suspicious_runtime_symbol_definitions` avisa
  quando uma `foreign function` redeclara um símbolo que a std também usa, como
  `strlen` ou `memcpy`, com `integer` (`i64`) no lugar de `size_t` (`usize`). O
  Titan não tem tipo para `size_t`. Nos alvos de 64 bits os dois têm o mesmo
  tamanho e passam no mesmo registrador, então o codegen emite
  `#[allow(suspicious_runtime_symbol_definitions)]` no bloco `extern "C"` (ADR
  0025).
- **O repositório passa a depender da estrutura de diretórios vizinha:**
  `titan-rust/` e `polars/` lado a lado. Um clone isolado do `titan-rust` não
  compila o `titan-data` sem o fork ao lado. É o mesmo arranjo que o fork do
  OpenCL-SDK terá na Fase 6.
- **Os warnings do Polars aparecem no build.** Dependência por caminho não tem
  os warnings limitados pelo Cargo como uma crate do registro, então o build de
  um programa com `import data` mostra os avisos do fork. É ruído, não erro.
- O default da máquina pode continuar em outra versão; o `rustup` instala o
  1.99.0 sob demanda ao entrar no diretório.
