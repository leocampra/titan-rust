# ADR 0028 — `titan-gpu`: o cudf reescrito em Rust, sobre OpenCL

## Status

Aceito.

## Contexto

A Fase 6 quer o `titan-data` rodando consultas na GPU sem mudar o contrato
`data.*` (ADR 0015). A ideia inicial era fazer um fork do cudf e trocar o CUDA
por OpenCL. A investigação descartou esse caminho:

- O Polars em Rust não usa CUDA. No Polars Python, a GPU é o `cudf_polars`:
  124 mil linhas de Python que recebem o plano otimizado e chamam o pylibcudf e
  o libcudf (226 mil linhas de C++/CUDA, 472 arquivos `.cu`). Nada disso entra
  num programa Rust nativo.
- O Polars em Rust tem o mesmo ponto de encaixe: `LazyFrame::_collect_post_opt`
  entrega a raiz do plano otimizado e as arenas `IR`/`AExpr`, logo antes da
  execução física.
- Para as primitivas de GPU (o papel de Thrust/CUB, RMM, jitify, cuCollections,
  nvcomp e KvikIO) já havia a `OpenCL::Compute`, criada no fork do OpenCL-SDK.

## Decisão

1. **Crate `titan-gpu` no workspace.** É o cudf reescrito em Rust, só no que o
   Titan precisa. O fork do cudf e o `cudf_polars` ficam como **referência de
   design** e não recebem mudanças. Módulos:
   - `sys`: FFI crua para a interface C da `OpenCL::Compute`;
   - `device`: `Device`, `Buffer` e `Kernel` seguros, com erros em português;
   - `column`: `Column` e `Table`, no molde do `Column` do cudf_polars;
   - `ops`: kernels OpenCL C próprios;
   - `engine`: tradutor e executor de planos.
2. **Fronteira C na `OpenCL::Compute`** (`compute_c.h`, `CApi.cpp`). Usa handles
   opacos, códigos de status em vez de exceções e kernels genéricos compilados
   pelo `program_cache`. O Rust só fala C, e a mesma fronteira serve a outras
   linguagens.
3. **Build sem CMake.** O `build.rs` compila as fontes C++ da `OpenCL::Compute`
   com o crate `cc` e linka o ICD loader do sistema. Quando só existe o
   `libOpenCL.so.1` de runtime, ele entra como `+verbatim`. A máquina de
   desenvolvimento não tem CMake, e o build fica menor.
4. **Tradução tudo-ou-nada.** O tradutor converte o plano **inteiro** a partir
   da raiz. Qualquer nó ou expressão não suportado manda a consulta toda para
   a CPU, sem resultado parcial, como o `callback.py` do cudf_polars. Um plano
   que só move dados, sem computação, também fica na CPU.
5. **Execução dentro do callback.** Traduzido o plano, a GPU o executa ali
   mesmo e a raiz vira um `IR::DataFrameScan` com o resultado. O fork do Polars
   não precisa de patch, nem de `AnonymousScan`.
6. **Seleção de motor por `TITAN_DATA_ENGINE`**:
   - `cpu`: sempre CPU.
   - `auto` (padrão): GPU quando há dispositivo e a consulta é suportada; senão
     CPU.
   - `gpu`: exige dispositivo. Erro da GPU é erro do programa, mas consulta não
     suportada continua indo para a CPU.

   `TITAN_GPU_DEVICE` escolhe o dispositivo pelo índice, e
   `TITAN_DATA_GPU_DEBUG=1` imprime o plano e o motivo de cada fallback.
7. **Feature `gpu` do `titan-data`, desligada por padrão.** Ela é ligada no
   programa por `titanc --gpu`, que acrescenta `features = ["gpu"]` ao
   `titan-data` no `Cargo.toml` gerado. A feature fica desligada até o executor
   ser validado em GPU real. Assim, programas com `import data` não pagam o C++
   nem dependem do OpenCL.
8. **O caminho da GPU só responde quando tem valor.** Em `titan-data/gpu.rs`,
   coluna não numérica, resultado nulo e consulta recusada devolvem a decisão
   ao código da CPU de sempre. Por isso as mensagens de erro e os casos de
   borda do contrato não mudam.
9. **Cache de kernels em disco.** Os kernels compilados ficam em
   `$XDG_CACHE_HOME/titan-gpu` (ou `~/.cache/titan-gpu`). `TITAN_GPU_CACHE_DIR`
   troca o diretório, e vazio desliga o cache. A primeira compilação no PoCL
   leva segundos por kernel; as seguintes leem o binário.

## Consequências

- **Semântica das reduções (Fatia 1):**
  - nulos ignorados; `propagate_nulls` respeitado;
  - a soma inclui NaN; mínimo e máximo ignoram NaN, salvo `propagate_nans` ou
    coluna só de NaN;
  - soma de vazio é 0; média, mínimo e máximo de vazio são nulos.
- **Tolerância de float:** a soma paralela não segue a ordem da CPU. Floats batem
  com tolerância relativa de 1e-12 (`f64`) ou 1e-5/1e-6 (`f32`, que acumula em
  `double` quando o dispositivo tem `fp64`). Inteiros são exatos e somam com wrap
  em 64 bits, convertidos depois para o dtype do schema. `f64` em dispositivo
  sem `fp64` cai para a CPU.
- **Concorrência:** criar contextos OpenCL em várias threads ao mesmo tempo
  derrubava o processo (ocl-icd 2.2 + PoCL). A interface C serializa a
  enumeração de plataformas e a criação de contextos, e há teste de regressão.
- **O repositório depende de dois vizinhos:** `../polars` (ADR 0027) e
  `../OpenCL-SDK`, com os submódulos inicializados.
- **Teste sem GPU real:** a máquina de desenvolvimento (WSL, GTX 1650) não expõe
  OpenCL na GPU. Os testes rodam no PoCL, o OpenCL na CPU, também com
  `POCL_MAX_WORK_GROUP_SIZE=16` para simular work-groups pequenos. Ligar a
  feature por padrão exige validar em hardware real.
- **Perfil dev:** com as dependências por caminho, o Cargo guardava debuginfo e
  cache incremental do Polars inteiro (14 GB). `[profile.dev.package."*"]` desliga
  os dois para o que não é do workspace.
