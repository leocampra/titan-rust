# ADR 0031 — Colunas residentes, texto, `ndarray` e IO de arquivo na GPU

## Status

Aceito.

## Contexto

A Fatia 4 da Fase 6 aproxima o `data` do que Pandas e NumPy oferecem:

- não reenviar dados à GPU a cada consulta;
- representar texto;
- ter arrays numéricos;
- ler arquivos direto para a GPU (o papel do KvikIO).

## Decisão

- **Colunas residentes** (`residencia.rs`):
  - os arrays do Arrow são imutáveis e compartilhados por `Arc`, então a chave
    do cache é a identidade do buffer: endereço, offset, máscara e dispositivo;
  - a entrada guarda um clone do array, o que mantém o buffer vivo e impede o
    reuso do endereço por outros dados enquanto a cópia existir;
  - LRU com limite `TITAN_GPU_RESIDENTES_MB` (padrão: 1/4 da memória do
    dispositivo, até 2 GiB);
  - só arrays de um chunk entram (um rechunk cria memória nova a cada vez);
  - os kernels nunca escrevem nas colunas de entrada, então compartilhar a cópia
    é seguro.
- **Texto** (`DType::Str`):
  - bytes contíguos, offsets `u32` e máscara;
  - `gather` em três kernels (tamanhos, scan, cópia), o que deixa texto passar
    como carga por filtro, sort e join;
  - comparações lexicográficas por bytes com coluna ou literal (o literal vira
    um array `__constant` no programa);
  - chaves de texto ficam para a CPU por enquanto.
- **`ndarray`** (`ndarray.rs`):
  - vetores e matrizes linha a linha sobre o mesmo `Buffer` das colunas;
  - operações elemento a elemento pelo compilador de expressões (mesma
    semântica), com promoção de tipo simplificada à moda do NumPy;
  - reduções, produto escalar, transposição e `matmul` com tiles em memória
    local (o tamanho do tile se adapta ao work-group do dispositivo);
  - conversão sem nulos de e para `Column`.
- **IO de arquivo**:
  - `clc_file_size`, `clc_file_read` e `clc_file_write` na interface C, sobre o
    `file_handle` (pread/pwrite paralelos em pedaços; modo mapeado);
  - no Rust, `Device::ler_arquivo`/`gravar_arquivo` e
    `Array::de_arquivo`/`para_arquivo`, o equivalente a `numpy.fromfile` e
    `tofile`;
  - novo status `CLC_ERROR_IO`, que no Rust vira `TipoErro::Arquivo`.

## Consequências

- **Contrato:** a API Rust do `titan-gpu` cobre as quatro frentes; a API Titan
  (`data.*`) para filtros, expressões e arrays ainda depende de decisão sobre
  como a linguagem expressa colunas e expressões (T104).
- **Tamanho do executável:** com `--gpu`, o programa linka o motor lazy do Polars
  (o caminho de CPU usa só a API eager). Medido no `dados.titan`: texto de
  ~25 MB → 50 MB; executável não stripado de 34,6 MB → 102,8 MB.
- **Cache de residência:** segura memória do host (o array de origem) além da do
  dispositivo. O limite controla só o dispositivo; o host é a própria memória do
  DataFrame, que o programa já mantinha.
