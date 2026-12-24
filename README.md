# titan-rust

Compilador, escrito em Rust, para uma linguagem tipada inspirada em Lua que gera
código Rust nativo. O projeto [Titan](../titan) original (escrito em Lua) serve
como **especificação de referência** de gramática, AST e sistema de tipos — não
como base de código. Veja [`PRD.md`](PRD.md) para o plano de tarefas completo e
[`docs/arquitetura.md`](docs/arquitetura.md) para o porquê das decisões abaixo.

Estado atual: **Fase 7 ("Titan Web")**, um framework web MVC na própria
linguagem. Um comando, `titan construir`, gera um executável com o servidor, o
JavaScript do navegador e o CSS, sem Node. O que ele oferece:

- **páginas e telas** com o mesmo código no servidor e no navegador;
- **formulários, contas, sessão e segurança** conferidos com o OWASP ASVS nível 1;
- **banco** com modelos e migrações no SQLite, no Postgres e no MySQL;
- **arquivos, e-mail, tarefas e admin**;
- **testes, geradores e implantação** pela CLI `titan`.

As fases anteriores são o compilador: a linguagem (0 a 2), as capabilities e os
dados sobre Polars (3), o language server e o primeiro self-hosting (4 e 5) e a
GPU, experimental (6).

## Para aprender

- [`curso/`](curso/README.md): 38 aulas em vídeo, da linguagem a um sistema web no
  ar. `curso/conferir.py` roda todas e diz qual deixou de funcionar.
- `scripts/pacote.sh` cria o `target/pacote/titan.tar.gz`: o Titan para quem só vai
  usar, sem o Polars nem este repositório.

## Como compilar

Da raiz do workspace (`titan-rust/`):

```bash
cargo build --release
```

Isso produz `target/release/titanc`.

O workspace fixa o **Rust 1.99.0** (`rust-toolchain.toml`; o `rustup` o instala
sob demanda) e espera o fork do Polars clonado ao lado, em `../polars`: o
`titan-data` depende dele por caminho
([ADR 0027](docs/adr/0027-toolchain-fixado-e-polars-por-fork.md)).

## Como rodar o hello world

```bash
./target/release/titanc examples/hello.titan
./hello
# → Olá, mundo!
echo $?
# → 0
```

## Como rodar o exemplo da Fase 1 (núcleo da linguagem)

```bash
./target/release/titanc examples/nucleo.titan
./nucleo
# → Fatorial de 5: 120
# → Fibonacci de 10: 55
echo $?
# → 0
```

## Como rodar o exemplo da Fase 2 (tipos compostos)

```bash
./target/release/titanc examples/compostos.titan
./compostos
echo $?
# → 0
```

`examples/compostos.titan` exercita record (construção, leitura e escrita de
campo), array (literal, `#`, indexação, mutação in-place por função, push via
`#res+1`), array de floats e map — inclusive as duas provas centrais da fase:
`local copia = qs; copia[1] = 999` não altera `qs` (semântica de valor,
[ADR 0006](docs/adr/0006-semantica-de-valor-clone-na-atribuicao.md)), e
`dobrar_estoque(qs)` muda o `qs` do chamador (parâmetros compostos por
`&mut`, [ADR 0007](docs/adr/0007-parametros-compostos-por-mut.md)).

## Como rodar o exemplo da Fase 3 (capability runtime `titan-data`)

```bash
./target/release/titanc examples/dados.titan
./dados
echo $?
# → 0
```

`examples/dados.titan` importa a capability `data` (`import data`), lê
`examples/vendas.csv`, imprime dimensões e colunas, extrai uma coluna como
array Titan (exercitando a Fase 2 sobre o resultado) e agrega uma coluna
**pelas duas formas equivalentes** — `data.soma(df, "valor")` (função de
módulo) e `df.soma("valor")` (método sobre o tipo opaco
`data.DataFrame`, [ADR 0014](docs/adr/0014-metodo-com-ponto-nao-dois-pontos.md)).

O método também pode ser chamado com dois-pontos, no idioma do Titan
original: `df:soma("valor")` gera exatamente o mesmo Rust que
`df.soma("valor")`. `.` é a forma preferida (é a mesma sintaxe do acesso a
campo e da função de módulo); `:` existe para quem traz código do original.

O `import` aceita alias: `import data as d` traz o módulo sob o nome `d`,
e a partir daí é `d` que qualifica tudo (`d.DataFrame`, `d.read_csv(...)`).
Com alias, o nome original sai de escopo — depois de `import data as d`,
`data.read_csv(...)` é erro de módulo não importado.

> **Custo de build/disco:** este é o único exemplo que invoca o `cargo
> build --release` sobre uma dependência do Polars — leva **~5 minutos** e
> deixa **~1,2GB** em `build/dados/target/` (build frio, medido em
> 2026-10-13 com o fork do Polars, [ADR 0027](docs/adr/0027-toolchain-fixado-e-polars-por-fork.md)).
> Como o `titanc` gera um projeto Cargo por programa compilado
> (`build/<nome>/`), esse custo é por programa, não uma vez só — um
> programa sem `import data` nunca paga esse preço
> ([ADR 0015](docs/adr/0015-api-data-como-contrato-backend-trocavel.md)).

### Agregações na GPU (Fase 6, experimental)

Com `titanc --gpu`, as agregações de `data.*` (`soma`, `media`, `minimo`,
`maximo`) passam pelo `titan-gpu`, o executor OpenCL do workspace
([ADR 0028](docs/adr/0028-titan-gpu-cudf-reescrito-em-rust-sobre-opencl.md)).
O programa e a saída não mudam; muda só onde a conta é feita:

```bash
./target/release/titanc --gpu examples/dados.titan
TITAN_DATA_ENGINE=gpu ./dados    # exige dispositivo OpenCL
TITAN_DATA_ENGINE=auto ./dados   # padrão: GPU se houver, senão CPU
TITAN_DATA_ENGINE=cpu ./dados    # sempre CPU
```

Requer o fork do OpenCL-SDK ao lado (`../OpenCL-SDK`, com `git submodule
update --init`) e um ICD loader do OpenCL (`libOpenCL.so.1`). Sem GPU com
OpenCL, o [PoCL](https://portablecl.org) serve como dispositivo na CPU. Outras
variáveis:

- `TITAN_GPU_DEVICE`: índice do dispositivo.
- `TITAN_GPU_CACHE_DIR`: cache dos kernels compilados (padrão
  `~/.cache/titan-gpu`; vazio desliga).
- `TITAN_DATA_GPU_DEBUG=1`: mostra o plano e por que uma consulta ficou na CPU.
- `TITAN_GPU_RESIDENTES_MB`: limite do cache de colunas mantidas na GPU entre
  consultas (`0` desliga).
- `TITAN_GPU_DUMP=1`: imprime o kernel OpenCL gerado para cada expressão.

O executor (`crates/titan-gpu`) já roda na GPU bem mais do que as quatro
agregações que o `data.*` expõe hoje. A exposição disso na linguagem ainda está
por decidir (T104):

- filtros e expressões por linha, compiladas num kernel único;
- `with_columns`, slice e sort multi-chave;
- `group_by`, `join` inner/left e `unique`
  ([ADR 0029](docs/adr/0029-expressoes-gpu-compiladas-em-kernel-unico.md),
  [ADR 0030](docs/adr/0030-relacional-por-ordenacao-nao-por-hash.md));
- texto, colunas residentes, arrays estilo NumPy (`matmul` incluso) e leitura de
  arquivo direto para a GPU
  ([ADR 0031](docs/adr/0031-colunas-residentes-texto-ndarray-e-io.md)).

## Como rodar o exemplo da Fase 4 (self-hosting: lexer em Titan)

```bash
./target/release/titanc examples/lexer.titan
./lexer examples/nucleo.titan
echo $?
# → 0
```

`examples/lexer.titan` importa `texto` e `io`, lê o `.titan` passado por
`args`, tokeniza um subconjunto do idioma (identificadores, palavras-chave,
inteiros, strings, comentários `--` e os símbolos da Fase 1/2) e imprime a
lista de tokens — um pedaço do compilador rodando na própria linguagem
([ADR 0020](docs/adr/0020-self-hosting-por-etapas.md)). O estilo é
deliberadamente deselegante (constantes como função no lugar de tipo soma,
estado da varredura num `record` passado por parâmetro no lugar de retorno
múltiplo) — evidência do que falta para a Fase 5, não defeito desta.

## Como rodar o projeto da Fase 5 (self-hosting: o pipeline em Titan)

```bash
./target/release/titanc --manifesto selfhost --out .
./titanself examples/nucleo.titan
# → -- tipos --
# → fatorial: (integer) -> integer
# → fibonacci: (integer) -> integer
# → main: ({string}) -> integer
# → -- arvore --
# → function fatorial(n: integer): integer
# →   if (n <= 1)
# →     return 1
# →   ...
echo $?
# → 0
```

`selfhost/` é um projeto multi-módulo declarado por
[`titan.toml`](selfhost/titan.toml), e não um arquivo solto: é assim que um
compilador escrito em Titan passa a caber em mais de um arquivo. Ele traz o
pipeline inteiro — `ast.titan` (a AST sobre tipos soma), `lexer.titan`,
`parser.titan` e `checker.titan` —, e o `main.titan` os amarra: lê o fonte,
tokeniza, parseia, checa, e imprime a **AST tipada** — as assinaturas que a
análise resolveu e a forma da árvore que o parser produziu.

A `ast.titan` é onde os tipos soma aparecem inteiros: `enum Exp` **recursivo de
verdade** (`ExpBinop(Loc, string, Exp, Exp)`), `enum Stat`, `enum TopLevel`,
`enum Var`, `enum Tipo` e `record Loc`.

As outras saídas do driver, cada uma uma etapa do pipeline:

```bash
./titanself                                 # a Exp de 1 + 2 * 3, percorrida com match
./titanself --tokens examples/nucleo.titan  # só o lexer: um token por linha
./titanself --arvore examples/nucleo.titan  # lexer + parser: a árvore sintática
./titanself --checar examples/nucleo.titan  # + o checker: "ok: <arquivo>" ou os erros
```

**Que o pipeline em Titan concorda com o `titanc` não é afirmação, é teste.**
Um teste de integração roda os dois sobre os mesmos `examples/*.titan` — o
`titanc` entra como lib ([ADR 0018](docs/adr/0018-titanc-lib-lsp-reusa-pipeline.md)),
com as mesmas funções `lex`/`parse`/`check` que o compilador de verdade usa — e
compara a lista de tokens, a forma da árvore e o conjunto de erros de tipo.
Divergência é falha de teste.

Vale ler `selfhost/ast.titan` lado a lado com `examples/lexer.titan`: o mesmo
compilador, antes e depois dos tipos soma. Lá, `TokenKind` é `integer` e cada
constante vira uma função sem argumento
(`function TK_NAME(): integer return 1 end`); aqui, cada variante carrega
exatamente os campos que tem, e esquecer um caso no `match` é erro do checker,
em português. O `Box` que fecha a recursão no Rust gerado é do codegen
([ADR 0026](docs/adr/0026-enum-recursivo-com-box-na-emissao.md)) — não aparece
no fonte Titan.

`examples/lexer.titan` continua **intocado**: é o registro histórico que o
[ADR 0020](docs/adr/0020-self-hosting-por-etapas.md) cita como evidência
empírica de que faltavam tipos soma. Consertá-lo destruiria a comparação.

O `titanc` lê o `.titan`, gera um projeto Cargo temporário em `build/<nome>/`,
compila-o com `cargo build --release` e copia o binário resultante para o
diretório atual como `<nome>`.

Para inspecionar o Rust gerado sem compilar:

```bash
./target/release/titanc --emit-rust examples/nucleo.titan
```

### CLI

```
titanc [--alvo rust|js|ambos] [--node] [--emit-rust] [--emit-js] [--manifesto DIR|ARQUIVO] [--out DIR] [--gpu] [-v] <arquivo.titan>
```

- `--alvo` — `rust` (padrão) gera o executável; `js` grava os módulos ES em
  `build/<nome>/cliente/` sem invocar o `cargo`; `ambos` faz os dois (veja
  "O segundo alvo: JavaScript" abaixo).
- `--node` — gera o JS para o Node em vez do navegador (libera a capability
  `io`; é a plataforma dos testes).
- `--emit-rust` — imprime o Rust gerado e para, sem invocar o `cargo`.
- `--emit-js` — imprime os módulos JS gerados e para.
- `--out DIR` — diretório onde `build/<nome>/` é criado e onde o executável
  final é copiado (default: diretório atual).
- `--gpu` — liga a feature `gpu` do `titan-data` no projeto gerado
  (agregações pelo executor OpenCL; veja acima).
- `-v` — mostra a invocação do `cargo build --release`.

> O `titanc` **não** é instalado no PATH global nesta fase — invoque sempre
> pelo caminho explícito (`./target/release/titanc` ou
> `./target/debug/titanc`).

## Como rodar o LSP e a extensão VS Code

```bash
cargo build --release
```

produz também `target/release/titan-lsp`, o language server (diagnósticos,
hover, go-to-definition, autocomplete — T48/T49/T50). Ele conversa por
stdio e nunca invoca o `cargo`: roda `lex → parse → check` em memória sobre
o buffer do editor ([ADR 0018](docs/adr/0018-titanc-lib-lsp-reusa-pipeline.md)).

Num projeto, ele analisa o programa inteiro a partir do `titan.toml` mais
próximo: os módulos, os templates, o manifesto e as traduções. O erro sai no
arquivo dele, mesmo fechado, e o completar conhece os módulos importados, as
colunas, as rotas, as mensagens e as props dos componentes, também nos
`.html` (T191, T192).

O cliente é a extensão em `editors/vscode/` (não publicada no marketplace),
que também dá o realce dos `.titan` e dos templates: `cd editors/vscode &&
npm install && npm run compile`, abrir essa pasta no VS Code e pressionar
**F5** sobe uma janela com a extensão carregada — veja
[`editors/vscode/README.md`](editors/vscode/README.md) para o que completa em
cada lugar e como apontar `titan.serverPath` para o binário compilado.

## Testes

```bash
cargo test
```

Cobre as unidades de cada etapa do pipeline (lexer, parser, checker, codegen,
driver) e um teste de integração que invoca o binário `titanc` de verdade,
conferindo stdout e exit code do executável gerado, além de uma suíte de casos
negativos (erro claro, nunca panic).

Os testes do servidor web sobem binários de verdade em portas livres de
`127.0.0.1` e falam HTTP com eles: `cargo test -p titan-web` (o runtime),
`cargo test -p titan-cli` (a CLI e os exemplos `examples/web/tarefas` e
`examples/web/loja`) e os testes `t130`–`t142` da integração do `titanc`.

A integração inteira do `titanc` roda em fatias paralelas, com as
dependências dos programas gerados compiladas uma vez só:
`scripts/testes-integracao.sh` (ou com trechos de nomes, como `t16 t175`).

Os testes no navegador (Playwright) rodam no servidor de homologação, nunca
no disco local: `e2e/navegador/rodar.sh` constrói a loja aqui, leva o
binário ao servidor e roda o Chromium num container de lá.

Os testes do alvo JS precisam do `node` no PATH; sem ele, avisam e passam. O
`cargo test -p titan-cliente` roda também o `node --test` do runtime. Os
oráculos Rust × JS mais pesados ficam fora da regressão e rodam à mão:

```bash
cargo build -p titanc
python3 crates/titan-cliente/oraculo/json/oraculo.py       # ~14 mil entradas JSON
python3 crates/titan-cliente/oraculo/selfhost/oraculo.py   # selfhost sobre 360 mutantes
```

## Relação com o Titan original

O [Titan](../titan) (`titan/`, escrito em Lua) já tem lexer, parser, AST,
checker e symbol table para uma linguagem muito parecida com esta. O
`titan-rust` **reaproveita o desenho** dessas etapas — mesma gramática, mesmos
nomes de nó de AST (`ExpString`, `StatCall`, `TopLevelFunc`...), mesma
estratégia de verificação de tipos em duas passadas — mas é uma
**implementação nova, em Rust, do zero**. Nada do código Lua é executado ou
transpilado; o Titan serve apenas como referência viva para conferir se o
comportamento bate.

O que **não** foi reaproveitado, e por quê, está em
[`docs/arquitetura.md`](docs/arquitetura.md) e em
[`docs/adr/0001-compilador-novo-em-rust.md`](docs/adr/0001-compilador-novo-em-rust.md).
Duas decisões da Fase 1 divergem deliberadamente do comportamento do Titan
original — o `for` numérico desaçucarado para `while`
([ADR 0004](docs/adr/0004-for-desacucarado-para-while.md)) e `and`/`or`
exigindo booleano estrito em vez de truthy/falsy
([ADR 0005](docs/adr/0005-and-or-boolean-estrito.md)). A Fase 2 soma mais
cinco: semântica de valor com `clone()` em vez de aliasing
([ADR 0006](docs/adr/0006-semantica-de-valor-clone-na-atribuicao.md)),
parâmetros compostos por `&mut` para preservar o idioma in-place
([ADR 0007](docs/adr/0007-parametros-compostos-por-mut.md)), indexação
checada no runtime com `T` em vez de `T?`
([ADR 0008](docs/adr/0008-indexacao-checada-e-variancia-invariante.md)),
records como `struct` nominal
([ADR 0009](docs/adr/0009-records-como-struct-rust-nominal.md)) e `string`
sempre `String`
([ADR 0010](docs/adr/0010-string-sempre-string.md)). A Fase 3 soma mais
cinco: `import data` como declaração de topo fixa, sem alias
([ADR 0011](docs/adr/0011-import-como-acucar-sintatico.md)), módulo como
`SymbolKind` em vez de `Type`
([ADR 0012](docs/adr/0012-modulo-como-symbolkind-nao-tipo.md)), tipo opaco
composto por herança de `is_composite`
([ADR 0013](docs/adr/0013-tipo-opaco-composto-por-heranca.md)), método
chamado com `.` em vez de `:`
([ADR 0014](docs/adr/0014-metodo-com-ponto-nao-dois-pontos.md)) e a API
`data.*` como contrato estável sobre um backend (Polars) trocável
([ADR 0015](docs/adr/0015-api-data-como-contrato-backend-trocavel.md)). A
Fase 4 soma mais cinco: acesso a texto por capability, não builtins nem
`s[i]` ([ADR 0016](docs/adr/0016-acesso-a-texto-por-capability.md)), `break`
sem `continue`
([ADR 0017](docs/adr/0017-break-sim-continue-nao.md) — a metade que recusava
`continue` foi superada na Fase 5 pelo
[ADR 0023](docs/adr/0023-continue-entra-com-o-incremento-no-topo.md)),
`titanc` exposto
como lib para o LSP reusar o pipeline
([ADR 0018](docs/adr/0018-titanc-lib-lsp-reusa-pipeline.md)), `tower-lsp`
com deps isoladas do `Cargo.toml` gerado
([ADR 0019](docs/adr/0019-lsp-tower-lsp-deps-isoladas.md)) e self-hosting
entregue por etapas, só o lexer nesta fase
([ADR 0020](docs/adr/0020-self-hosting-por-etapas.md)). A Fase 5 soma mais
quatro: bitwise exigindo `integer` estrito, sem coagir `float`
([ADR 0021](docs/adr/0021-bitwise-exige-integer-sem-coercao.md)), o `for`
numérico como `loop` com o incremento no topo — que supera o ADR 0004
([ADR 0022](docs/adr/0022-for-como-loop-com-incremento-no-topo.md)) —,
`continue` entrando na linguagem com o mesmo desenho de `break`
([ADR 0023](docs/adr/0023-continue-entra-com-o-incremento-no-topo.md)) e o
`for`-in como `for` nativo do Rust, com mutação do container durante a
iteração recusada pelo checker
([ADR 0024](docs/adr/0024-for-in-nativo-sem-mutacao-do-container.md)).

`titan/` e `lua/` (usado para checar comportamento de referência do Lua) são
**somente leitura** neste repositório — repositórios de terceiros, nunca
editados.

## O que já está implementado

Fase 0 (hello world) + Fase 1 (núcleo da linguagem) + Fase 2 (tipos
compostos) + Fase 3 (capability runtimes) + Fase 4 (self-hosting / LSP):

- `function`/`local function`, `local x [: T] = exp`, `return`.
- Operadores aritméticos `+ - * / % ^`, relacionais `== ~= < > <= >=`,
  lógicos `and or not`, unário `-`/`not`; `..` (concatenação, coage
  número→string).
- Controle de fluxo: `if`/`elseif`/`else`, `while`, `repeat`/`until`,
  `for` numérico (`for x = start, finish[, inc] do ... end`), `for`-in sobre
  array e map (`for x in v do ... end`, `for k, v in m do ... end` — Fase 5,
  T71, [ADR 0024](docs/adr/0024-for-in-nativo-sem-mutacao-do-container.md)),
  `break` ([ADR 0017](docs/adr/0017-break-sim-continue-nao.md)) e `continue`
  (Fase 5, T63 — o `for` passou a ser emitido como `loop` com o incremento no
  topo, [ADR 0022](docs/adr/0022-for-como-loop-com-incremento-no-topo.md) e
  [ADR 0023](docs/adr/0023-continue-entra-com-o-incremento-no-topo.md)).
- Atribuição single-target: `nome = exp` para local já declarada, incluindo
  `v[i] = x` e `p.campo = x`.
- Tipos compostos: `array` (`{T}`, literal, indexação `v[i]`, `#v`, mutação
  in-place por função via `&mut`), `record` (declaração `record Nome ... end`,
  literal exaustivo, leitura/escrita de campo `p.campo`) e `map`
  (`{K: V}`, `map_get`/`map_set` via indexação).
- `import data`/`import texto`/`import io` (declaração de topo, sem alias) e
  namespaces de módulo (`data.read_csv(...)`, `texto.byte(...)`,
  `io.ler_arquivo(...)`).
- Tipos opacos de capability (`data.DataFrame`) e métodos com ponto sobre
  eles (`df.soma("valor")`, açúcar da forma de módulo
  `data.soma(df, "valor")`).
- Capability runtime `titan-data`: leitura de CSV (`data.read_csv`),
  inspeção (`linhas`, `colunas`, `coluna_integer`/`coluna_float`) e
  agregação (`soma`, `media`, `minimo`, `maximo`) sobre Polars.
- Capability runtime `titan-texto`
  ([ADR 0016](docs/adr/0016-acesso-a-texto-por-capability.md)):
  - acesso por byte: `byte`, `sub`, `para_inteiro`, `de_inteiro`, `tamanho`;
  - o texto inteiro: `minusculas`, `maiusculas`, `apara`, `sem_acentos`,
    `contem`, `comeca_com`, `termina_com`, `troca`, `divide` e `junta`.
- Capability runtime `titan-io`: leitura de arquivo (`ler_arquivo`).
- `titan-lsp`: diagnósticos, hover, go-to-definition e autocomplete sobre o
  pipeline `lex → parse → check`, sem invocar o `cargo`
  ([ADR 0018](docs/adr/0018-titanc-lib-lsp-reusa-pipeline.md),
  [ADR 0019](docs/adr/0019-lsp-tower-lsp-deps-isoladas.md)), com extensão
  mínima para VS Code (`editors/vscode/`).
- `examples/lexer.titan`: lexer do Titan escrito em Titan, sobre `texto` e
  `io` — prova de self-hosting parcial
  ([ADR 0020](docs/adr/0020-self-hosting-por-etapas.md)).
- `selfhost/`: o pipeline `lexer → parser → checker` escrito em Titan, sobre
  tipos soma e módulos de usuário, validado contra o `titanc` por um teste de
  oráculo que compara tokens, forma da árvore e erros de tipo — veja "Como
  rodar o projeto da Fase 5" acima.
- Tipos opcionais (`T?`), com estreitamento por `if x ~= nil then`.
- Cast de tipo (`exp as T`) e o tipo `value` — veja a seção abaixo.
- `foreign function` (Fase 5, T73): chamada a funções C, com assinatura
  escrita em Titan — veja a seção abaixo
  ([ADR 0025](docs/adr/0025-foreign-function-com-assinatura-titan.md)).
- Fase 7, Fatia 0 (a base da linguagem para o Titan Web): métodos em record,
  efeitos `assincrono`/`falivel` inferidos, capabilities `tempo` e `json`, e
  regras de validação nos campos — veja "A base do Titan Web" abaixo.
- Fase 7, Fatia 1: o segundo alvo, JavaScript em módulos ES, com a mesma
  saída do binário Rust — veja "O segundo alvo: JavaScript" abaixo.
- Fase 7, Fatia 2: o servidor web gerado (`rotas`, OpenAPI, estado) e a CLI
  `titan` — veja "O servidor web e a CLI `titan`" abaixo.
- Fase 7, Fatia 3: componentes com templates, telas (SSR + SPA), ilhas, CSS
  com escopo e o build do cliente para produção — veja "Componentes, telas e
  ilhas" abaixo.
- Fase 7, Fatia 4: `decimal` e datas, `modelo` com relações, consultas
  tipadas, Active Record, transação por requisição, migrações e sementes no
  SQLite, no Postgres e no MySQL — veja "Modelos, banco e migrações" abaixo.
- Fase 7, Fatia 5: sessão num cookie cifrado, CSRF, formulários tipados com
  PRG e aprimoramento progressivo, páginas de erro em HTML e a conferência
  com o OWASP ASVS nível 1 — veja "Formulários, sessão e segurança" abaixo.
- Fase 7, Fatia 6: contas (`titan gerar autenticacao`), upload e arquivos,
  e-mail, tarefas e agendador, cache, admin dos modelos, traduções e login por
  OIDC — veja "Contas, arquivos, tarefas e admin" abaixo.
- Fase 7, Fatia 7: os testes do programa em Titan (`titan testar`), os
  geradores (`titan gerar recurso`), o editor no projeto inteiro e a implantação
  (`titan gerar implantacao`) — veja "Os testes do programa", "Os geradores" e
  "Pôr no ar" abaixo.

### Cast `as` e o tipo `value`

`exp as T` converte entre números e de/para `value`. **Cast não é parsing**:
`"3" as integer` é erro de compilação, não a leitura do número dentro da
string.

```lua
local a: float = 1 as float        -- 1.0
local b: integer = 3.9 as integer  -- 3
local c: integer = -3.9 as integer -- -3
```

> **`as integer` trunca, `//` faz piso.** `-3.9 as integer` é **-3** (corta a
> parte fracionária, indo em direção a zero), enquanto `-7 // 2` é **-4**
> (arredonda para menos infinito, como no Lua). São duas operações
> diferentes, e a diferença só aparece com número negativo — é a pegadinha
> que vale ler duas vezes.

`value` é o topo do gradual typing: **qualquer** tipo sobe para ele, e a
subida **copia** (um `{integer}` convertido para `value` não fica aliasado ao
array de origem, seguindo o
[ADR 0006](docs/adr/0006-semantica-de-valor-clone-na-atribuicao.md)).

```lua
local v: value = 42 as value
local n: integer = v as integer    -- 42
```

A descida é checada **em tempo de execução** e só vai a tipo primitivo
(`boolean`, `integer`, `float`, `string`): se o `value` guardar outro tipo, o
programa aborta com mensagem em português e código 1, nunca com um panic do
Rust. Ela também **não converte nem formata** — um `integer` guardado não
desce como `float` nem como `"42"`; para isso, escreva os dois passos
(`v as integer as float`), e aí a conversão fica visível no fonte.

### `for`-in sobre array e map

`for x in v do ... end` percorre um `{T}`; `for k, v in m do ... end` percorre
um `{K: V}`, ligando chave e valor. `break` e `continue` valem lá dentro como
em qualquer outro laço.

```lua
local notas: {integer} = {7, 9, 10}
local soma: integer = 0
for n in notas do
    soma = soma + n
end

local idades: {string: integer} = {["ana"] = 30, ["bia"] = 25}
for nome, idade in idades do
    print(nome .. " tem " .. idade)
end
```

A variável do laço é uma **cópia** do elemento, coerente com a semântica de
valor do [ADR 0006](docs/adr/0006-semantica-de-valor-clone-na-atribuicao.md):
escrever nela não alcança o container.

> **A ordem de iteração de um map é não especificada.** `{K: V}` é um
> `HashMap` do Rust, que não garante ordem nenhuma — nem a de inserção, nem a
> das chaves, e nem a mesma ordem entre duas execuções do mesmo binário. Quem
> espera ordem de inserção (o reflexo de quem vem do Lua com tabelas
> pequenas) precisa ordenar as chaves antes de iterar. É a diferença
> observável que mais morde nesta construção.

**Mutar o container durante a iteração é erro de compilação**, em português,
antes de o `rustc` ver o programa
([ADR 0024](docs/adr/0024-for-in-nativo-sem-mutacao-do-container.md)). Contam
como mutação escrever no container (`v = ...`, `v[i] = ...`, `v.campo = ...`)
e passá-lo como argumento de função — porque parâmetro composto é `&mut`
([ADR 0007](docs/adr/0007-parametros-compostos-por-mut.md)).

```lua
for x in v do
    v[1] = 0   -- erro: não é possível modificar 'v' dentro do `for`-in
end            --       que itera sobre ele
```

Quem precisa mutar enquanto percorre escreve um `for` numérico sobre os
índices, que não passa por essa restrição.

### `foreign function` — a porta de FFI

`foreign function` declara uma função externa, com a assinatura escrita em
Titan. Não tem corpo, e por isso não tem `end`.

```lua
foreign function abs(n: integer): integer
foreign function strlen(s: string): integer

function main(args: {string}): integer
    print("abs(-7) = " .. abs(-7))       -- 7
    print("strlen = " .. strlen("titan")) -- 5
    return 0
end
```

O símbolo é resolvido pelo linker; a libc já vem linkada com a std, então
**nenhuma dependência nova entra no `Cargo.toml` gerado**. No Rust emitido,
cada declaração vira um bloco `unsafe extern "C"` e cada chamada sai envolta
em `unsafe` — o código gerado diz em voz alta o que a declaração assumiu.

A grafia do Titan original (`foreign import stdio "stdio.h"`) **não existe
aqui**: ela nomeia um header C e deixa as assinaturas implícitas, o que
exigiria parsear C — um gerador de bindings, que esta porta deliberadamente
não é ([ADR 0025](docs/adr/0025-foreign-function-com-assinatura-titan.md)).
Escrevê-la dá erro que aponta a grafia que existe.

> **Só escalares e `string` atravessam a fronteira.** `integer`, `float`,
> `boolean` e `string`; `nil` vale só como retorno (o `void` do C). `{T}`,
> `{K: V}`, `record`, `value` e `T?` são recusados pelo **checker**, com
> mensagem em português, antes de o `rustc` ver o `extern "C"` — o layout
> deles é escolhido pelo Rust, e nenhuma função C sabe lê-lo. Retorno
> múltiplo também: a ABI C devolve um valor só.

```lua
record Ponto
    x: integer
    y: integer
end

foreign function dist(p: Ponto): float
-- erro: o parâmetro 'p' de `foreign function dist` é Ponto, que não
--       atravessa a fronteira de FFI; só integer, float, boolean e
--       string atravessam.
```

`string` é a única que custa conversão: na ida vira `CString` (uma `string`
com byte zero no meio aborta em português — em C a string termina no primeiro
zero), e na volta vira `string` a partir do `char*`, com o ponteiro nulo
checado.

**A assinatura errada continua sendo erro de quem escreve.** O compilador
garante que os tipos declarados atravessam a fronteira; não garante que eles
são os tipos que a função externa realmente tem — declarar `foreign function
abs(n: float): float` para a `abs` da libc compila e produz lixo. É o mesmo
contrato de qualquer FFI, e é por isso que a declaração é explícita em vez de
gerada.

## Tipos soma: `enum` e `match`

Um `enum` declara um tipo com variantes, cada uma com zero ou mais campos
posicionais. Variante sem campo não leva parênteses, na declaração nem na
construção.

```lua
enum Exp
    ExpInteger(integer)
    ExpBinop(string, Exp, Exp)
end
```

**A recursão é o ponto.** `ExpBinop` carrega dois `Exp`, e é isso que faz o
tipo servir para uma AST — a do parser do Titan escrito em Titan, inclusive.
Em Rust esse tipo precisaria de indireção para ter tamanho finito; o
compilador a insere sozinho, e `Box` nunca aparece no fonte Titan
([ADR 0026](docs/adr/0026-enum-recursivo-com-box-na-emissao.md)). É a
diferença em relação a `record`, que segue rejeitando recursão: um `enum`
expressa a base do recursivo numa variante sem payload, um `record` não teria
como.

`match` desmonta o valor, como comando ou como expressão. Os braços ligam os
campos a nomes locais, que só existem dentro do braço, e `_` é o curinga.

```lua
function avalia(e: Exp): integer
    local r: integer = match e with
        ExpInteger(n) then
            n
        ExpBinop(op, l, d) then
            aplica(op, avalia(l), avalia(d))
    end
    return r
end
```

> **A exaustividade é conferida pelo checker, em português.** Um `match` que
> deixa variante de fora não compila, e a mensagem diz **quais** faltam — em
> vez de o `rustc` reclamar em inglês sobre o `match` gerado, que o usuário não
> escreveu. Braço duplicado, variante inexistente, variante de outro `enum` e
> aridade errada dão erros distintos, porque levam a correções distintas. Um
> `_` que vem **depois** de todas as variantes é **aviso**, não erro: o código
> está correto, e o `_` é justamente o que se quer se o `enum` crescer. Já um
> braço de variante depois do `_` é **erro** — ele jamais executa.

```lua
enum Cor
    Vermelho
    Verde
    Azul
end

match c with
    Vermelho then
        return 0
end
-- erro: `match` não cobre todas as variantes de 'Cor': falta(m) Verde, Azul.
--       Acrescente um braço para cada uma, ou um `_`.
```

Nomes de variante são **únicos no programa inteiro**: a construção
`ExpInteger(42)` se escreve igual a uma chamada de função e não diz de que
`enum` ela vem, então é o nome que decide. Pela mesma razão, uma variante não
pode se chamar como uma função já declarada.

Um valor de tipo soma tem semântica de valor como qualquer composto
([ADR 0006](docs/adr/0006-semantica-de-valor-clone-na-atribuicao.md)): `local
b = a` copia, e mutar o que um braço ligou não alcança o valor escrutinado.
Mas ele **não** é passado por `&mut` como array/map/record — vai por valor,
como um escalar. Duas coisas que um `enum` não faz: subir para `value` (o
`value` guarda primitiva, array, map, record e opcional — extraia o conteúdo
com `match` primeiro) e atravessar a fronteira de FFI.

## A base do Titan Web (Fase 7, Fatia 0)

A Fatia 0 do plano do framework web (`../plano-web.md`) acrescenta à
linguagem o que um modelo de aplicação web precisa:

```titan
import json
import tempo

record Produto
    nome: string     tamanho 1..40
    preco: float     minimo 0
    tipo: string     um_de("fisico", "digital"), padrao "fisico"
    estoque: integer minimo 0, padrao 0
end

function Produto.novo(nome: string, preco: float): Produto
    return {nome = nome, preco = preco}
end

function Produto:repor(n: integer)
    tempo.esperar(10)          -- assíncrona e falível: quem chama herda
    self.estoque = self.estoque + n
end

function main(args: {string}): integer
    local p = Produto.novo("caneta", 2.5)
    p.repor(3)
    print(json.codifica(p))

    local q = json.decodifica("{\"nome\": \"\", \"preco\": -1}") as Produto
    local erros = q.validar()
    print(#erros .. " erros; nome: " .. erros["nome"] .. "; preco: " .. erros["preco"])
    return 0
end
```

```
{"estoque":3,"nome":"caneta","preco":2.5,"tipo":"fisico"}
2 erros; nome: deve ter entre 1 e 40 caracteres; preco: deve ser no mínimo 0
```

- **Métodos em record**
  ([ADR 0032](docs/adr/0032-metodos-em-record.md)):
  - `function R:m()` declara um método, com `self`;
  - `function R.f()` declara uma função associada;
  - a chamada é `p.m()` ou `p:m()`, e entre módulos
    `modelos.Produto.novo(...)`.
- **Efeitos inferidos**
  ([ADR 0033](docs/adr/0033-efeitos-inferidos-assincrono-e-falivel.md)):
  - não há sintaxe. Quem chama algo assíncrono ou falível herda o efeito, e
    o Rust gerado ganha `async`/`.await` e `Result`/`?`;
  - um erro não tratado chega ao `main`, que imprime a mensagem em stderr e
    sai com código 1.
- **Capability `tempo`:** `tempo.esperar(ms)` (assíncrona e falível) e
  `tempo.duracao_ms("2s")` (falível; aceita `ms`, `s`, `m` e `h`).
- **Capability `json`**
  ([ADR 0034](docs/adr/0034-json-por-capability-com-as.md)):
  - `json.codifica(x)` e `json.decodifica(texto) as T`, para record, enum,
    `T?`, array e map;
  - as chaves saem em ordem alfabética;
  - o erro diz o caminho do campo:
    `json.decodifica: no campo 'itens[2].preco': esperava float, veio a string "caro".`
- **Regras de validação**
  ([ADR 0035](docs/adr/0035-regras-de-validacao-nos-campos.md)):
  - `tamanho`, `minimo`, `maximo`, `formato email|url|"regex"`, `um_de` e
    `padrao`, depois do tipo do campo;
  - regra incompatível com o tipo é erro de compilação;
  - `validar()` devolve `{string: string}` com o caminho do campo
    (`itens[2].preco`) e a mensagem;
  - `padrao` preenche o campo omitido no literal e no JSON.
- `#` vale também sobre map (número de entradas).

## O segundo alvo: JavaScript (Fase 7, Fatia 1)

O mesmo programa compila para JavaScript, para rodar no navegador (as telas
SPA do Titan Web) ou no Node
([ADR 0036](docs/adr/0036-alvo-javascript-com-paridade-por-oraculo.md)):

```bash
./target/release/titanc --alvo js examples/hello.titan
node build/hello/cliente/src/hello.js
# → Olá, mundo!

# os dois alvos de uma vez (o exemplo de "A base do Titan Web", salvo como produto.titan):
./target/release/titanc --alvo ambos --node produto.titan
./produto && node build/produto/cliente/src/produto.js   # a mesma saída duas vezes
```

- **Saída:** um módulo ES por módulo Titan em `build/<nome>/cliente/src/`, o
  runtime (`crates/titan-cliente/js/`, sem dependências) em `src/titan/` e um
  `package.json`. O código gerado é legível e não cita globais do JS.
- **A mesma saída que o binário Rust**, com stdout, stderr e código de saída
  iguais, inclusive as mensagens de erro do runtime e as do
  `json.decodifica`. Quem confere:
  - os testes de integração (`hello`, `nucleo`, `compostos` e `lexer`
    rodam nos dois alvos);
  - o compilador auto-hospedado inteiro (`selfhost/`), que roda no `node`;
  - os oráculos de `crates/titan-cliente/oraculo/`.
- **Capabilities por alvo:**
  - `texto`, `json` e `tempo` existem nos dois alvos;
  - `io` só existe com `--node`, porque o navegador não tem sistema de
    arquivos;
  - `data` (Polars) só existe no Rust;
  - a recusa é erro de compilação, com o prefixo "alvo JS:".
- **Integer só até ±(2^53 − 1)** no JS, o maior inteiro exato do `Number`.
  Fora disso, o programa para com mensagem em vez de dar outro resultado. Um
  literal fora da faixa é erro de compilação no alvo JS.

## O servidor web e a CLI `titan` (Fase 7, Fatia 2)

Um programa com `rotas` vira um servidor HTTP (axum), com a documentação
OpenAPI gerada na compilação. O controlador é uma função Titan comum: de onde
vem cada parâmetro e qual o status da resposta saem dos tipos
([ADR 0038](docs/adr/0038-rotas-e-o-servidor-gerado.md)).

```titan
import controle
import acesso

rotas api "/api"
    recurso "/tarefas" -> controle              -- lista, cria, mostra, atualiza, remove
    get "/resumo" -> controle.resumo
    grupo "/admin" com acesso.exige_token
        delete "/tarefas" -> controle.zera
    end
end

rotas web
    get "/" -> inicio                           -- string numa rota web: HTML
end
```

```bash
cargo build --release -p titan-cli
./target/release/titan novo loja          # o esqueleto em ./loja
./target/release/titan rotas loja         # a tabela, sem compilar Rust
./target/release/titan servir loja        # compila rápido, sobe em 127.0.0.1:8000 e recompila ao salvar
./target/release/titan construir loja     # o binário de release: loja/loja
```

- **Parâmetros:** `{id}` do caminho casa pelo nome; um record é o corpo JSON
  (em `post`/`put`/`patch`) ou a query campo a campo (em `get`/`delete`); um
  escalar ou `T?` é a query; `web.Requisicao` é a requisição.
- **Respostas:** JSON 200 (201 no `cria`); nada → 204; `T?` → 404 no `nil`;
  `web.Resposta` como veio (e `web.Resposta?` com 404 no `nil`). Erros de entrada respondem 400, 404 ou 422 (todos
  os campos de uma vez, com as regras do record); uma falha no controlador
  responde 500 com um id, sem derrubar o servidor, e o log JSON guarda a causa.
- **Estado:** variáveis de módulo (`local` no topo,
  [ADR 0037](docs/adr/0037-variaveis-de-modulo-e-efeito-estado.md)) duram
  entre requisições; se a requisição falha no meio, o estado volta ao de antes.
- **OpenAPI 3.1** em `/openapi.json` e `./app openapi`, com as regras de
  validação como JSON Schema, e a página `/docs` para experimentar a API
  ([ADR 0039](docs/adr/0039-openapi-gerado-pelo-compilador.md)).
- **Build compartilhado:** a CLI compila as dependências (axum, tokio, serde)
  uma vez por máquina, em `~/.cache/titan/alvo` (`TITAN_TARGET_DIR`). Build
  frio de 16 s, incremental de 1,5 s
  ([ADR 0040](docs/adr/0040-cli-titan-e-build-compartilhado.md)).
- **Variáveis de ambiente do servidor:** `TITAN_ENDERECO` (padrão
  `127.0.0.1:8000`) e `TITAN_CORS` (origens permitidas; sem ela, nenhum CORS).

O exemplo completo está em [`examples/web/tarefas`](examples/web/tarefas).

## Componentes, telas e ilhas (Fase 7, Fatia 3)

Um componente é declarado em Titan, com o HTML e o CSS ao lado. O servidor e
o navegador o desenham com o mesmo código, compilado para os dois alvos
([ADR 0041](docs/adr/0041-componentes-e-templates-desacucarados.md)).

```titan
componente Comprar
    prop produto: integer
    estado quantidade: integer = 0
    function adiciona()
        quantidade = quantidade + 1
    end
    visao "comprar.html"
    estilo "comprar.css"
end
```

```html
<div class="comprar">
  {#se quantidade == 0}
    <button onclick={adiciona}>Adicionar ao carrinho</button>
  {:senao}
    <span>{quantidade} no carrinho</span>
  {/se}
</div>
```

- **`{x}`** mostra texto, número, `decimal` e data, sempre escapados. De um
  opcional (`{gasto.nota}`, com `nota: string?`), o `nil` não escreve nada.
- **Página SSR:** um controlador de `rotas web` que devolve um componente
  responde o HTML dele.
- **Tela** (`get "/p/{id}" -> detalhe como tela`): a primeira página vem do
  servidor, e o navegador navega para as outras telas sem recarregar, só com
  as props. O link para o que não é tela recarrega a página
  ([ADR 0043](docs/adr/0043-telas-ilhas-e-navegacao.md)).
- **Ilha** (`<carrinho.Comprar produto={p.id} carregar="visivel" />`): um
  pedaço interativo numa página SSR, montado quando aparece, quando o
  navegador fica ocioso ou no primeiro sinal de uso.
- **Reatividade:** cada evento refaz o HTML do componente, e o runtime o
  aplica no DOM só onde mudou, sem DOM virtual
  ([ADR 0042](docs/adr/0042-reatividade-por-invalidacao-e-morph.md)).
- **CSS com escopo:** o `.grade` de um componente não pega o de outro.
- **Build do cliente:** JS minificado com hash no nome, importmap, CSP sem
  `unsafe-inline`, cache imutável e `publico/`. O runtime de uma tela tem
  5,2 KB com gzip
  ([ADR 0044](docs/adr/0044-css-com-escopo-e-o-build-do-cliente.md)).
- **Atributo com `boolean`:** `disabled={x}` aparece ou some. Os `aria-*` de
  verdadeiro ou falso (`aria-pressed`, `aria-expanded`...) saem sempre, com
  `"true"` ou `"false"`, que é o que o leitor de tela espera.
- **Segurança por construção:** `<script>`, `<style>`, `style=` e
  JavaScript inline no template são erros de compilação; texto e atributos
  são escapados, e URL perigoso vira `#`.

O exemplo completo é a loja em [`examples/web/loja`](examples/web/loja)
(veja o passo a passo do banco na seção seguinte).

## Modelos, banco e migrações (Fase 7, Fatia 4)

Os tipos `decimal` (exato), `data` e `data_hora` são da linguagem, com o mesmo
resultado no servidor e no navegador
([ADR 0045](docs/adr/0045-decimal-e-datas.md)). Um `modelo` é uma tabela:

```titan
modelo Categoria
    nome: string  tamanho 1..60, unico
    gastos: {Gasto}
end

modelo Gasto
    descricao: string  tamanho 1..200
    valor: decimal     minimo 0.01
    dia: data          indice
    categoria: Categoria?
    criado_em: data_hora  automatico
end

record NovoGasto          -- o que chega de fora é um record, não o modelo
    descricao: string
    valor: decimal
    dia: data
    categoria_id: integer?
end

function do_mes(c: Categoria, desde: data): {Gasto}
    return Gasto.onde(categoria_id == c.id and dia >= desde).ordenar_desc(valor).todos()
end

function registra(dados: NovoGasto): Gasto
    return Gasto.criar(dados)   -- as regras e o `unico` viram 422 numa rota
end
```

- **Consultas tipadas:** dentro de `onde`, `ordenar` e `selecionar`, o nome
  de um campo é a coluna, e o resto vai como parâmetro. Os tipos, as
  agregações e o agrupamento são conferidos na compilação
  ([ADR 0047](docs/adr/0047-dsl-de-colunas-e-efeitos-do-banco.md)).
- **Active Record:** `criar`, `buscar`, `g:salvar()`, `g:excluir()`,
  `atualizar`/`excluir` em massa, `com(categoria)` para carregar relações,
  e `g:ligar(tags, t)` no muitos para muitos
  ([ADR 0046](docs/adr/0046-modelo-e-titan-db.md)).
- **Efeitos:** quem lê ou escreve no banco é inferido. Um `get` que escreve é
  erro de compilação (a saída é `permite escrita`), e quem escreve roda numa
  transação por requisição.
- **Bancos:** `[web] bancos = ["sqlite", "postgres", "mysql"]` no
  `titan.toml` escolhe os drivers, e `TITAN_BANCO_URL` diz qual usar.
- **Migrações** ([ADR 0048](docs/adr/0048-migracoes-e-sementes.md)):

  ```sh
  titan migracao criar            # migracoes/0001_inicial.toml, pelos modelos
  titan migracao sql 1            # o SQL de cada banco, para revisar
  ./app migracao aplicar          # e reverter [n], estado, sql
  ./app semear                    # [web] sementes = "src/sementes.titan"
  ./app                           # não sobe com migração pendente
  ```

- **A matriz dos três bancos:** `scripts/testes-bancos.sh` sobe o Postgres 18
  e o MySQL 8.4 no servidor de homologação, roda a mesma suíte e os apaga no
  fim.

- **Buscar:** `nome.contem(x)` compara letra por letra, e
  `nome.procura(x)` é o da caixa de busca: não liga para maiúsculas, acentos
  nem espaços nas pontas, e dá o mesmo resultado nos três bancos.
- **O SQLite roda em WAL:** quem lê não espera quem grava. Para copiar um
  banco no ar, use `VACUUM INTO` ou o `.backup` do `sqlite3`, e não o `cp`.

A loja de exemplo usa tudo isso num SQLite:

```sh
cd examples/web/loja
export TITAN_BANCO_URL=sqlite://loja.db
export TITAN_ARQUIVOS=disco:.titan/arquivos   # as fotos
export TITAN_SMTP_URL=log:                    # os e-mails saem no log
export TITAN_SEGREDO=$(openssl rand -base64 48)
titan construir && ./loja migracao aplicar && ./loja semear && ./loja
```

## Formulários, sessão e segurança (Fase 7, Fatia 5)

O formulário sai do record que a rota recebe. Na loja de exemplo, a página
de avaliar:

```html
<form acao={rota("avalia", produto.id)} class="avaliacao">
  <label for="nome">Seu nome</label>
  <input id="nome" name="nome" autocomplete="name">
  <label for="nota">Nota, de 1 a 5</label>
  <input id="nota" name="nota" inputmode="numeric">
  <button>Enviar avaliação</button>
</form>
```

```titan
rotas web
    erro -> paginas.erro
    get "/p/{id}/avaliar" -> avaliar
    post "/p/{id}/avaliar" -> avalia
end

function avalia(id: integer, a: avaliacoes.NovaAvaliacao): web.Resposta
    if avaliacoes.ja_avaliou(id, a.nome) then
        return web.invalido({["nome"] = "você já avaliou este produto"})
    end
    avaliacoes.cria(id, a)
    sessao.avisa("Obrigado pela avaliação, " .. a.nome .. "!")
    return web.redireciona(rota("detalhe", id))
end
```

- **O formulário** ([ADR 0050](docs/adr/0050-formularios-tipados-e-aprimoramento-progressivo.md)):
  - o `<form acao>` ganha o método, o token CSRF, o `_volta` e, em cada
    campo, os atributos do tipo e das regras (`required`, `maxlength`,
    `min`...), o valor reenviado e o lugar do erro;
  - o campo que não existe no record não compila;
  - o envio que falha volta à página com os erros e o que foi digitado
    (PRG). Vêm todos de uma vez: um número que não se lê não esconde o campo
    vazio ao lado.

  Com JavaScript, o `formulario.js` mostra os erros sem recarregar, com
  as mesmas regras do servidor; sem ele, tudo funciona como HTML.
- **A senha à vista:** `<button type="button" data-titan-mostra="senha"
  hidden>` mostra o que se digitou no campo de id `senha`, e `<meter
  data-titan-forca="senha" min="0" max="4" hidden>` mede a força. Os dois só
  aparecem com JavaScript.
- **A regra D1:** alteração só por página do servidor. O formulário que
  altera dados numa tela ou numa ilha não compila.
- **A sessão** ([ADR 0049](docs/adr/0049-sessao-em-cookie-cifrado-e-csrf.md)):
  - fica num cookie cifrado e autenticado (`TITAN_SEGREDO`), `HttpOnly`,
    `SameSite=Lax`, e `Secure` com o prefixo `__Host-` fora do loopback;
  - o flash (`sessao.avisa`/`aviso`) vale na requisição seguinte;
  - toda alteração das `rotas web` exige o token CSRF, e a de outro site é
    recusada pela origem.
- **As páginas de erro** ([ADR 0051](docs/adr/0051-paginas-de-erro-e-a-linha-de-base-de-seguranca.md)):
  - quem pede HTML recebe uma página (a padrão, ou a do componente de
    `erro -> f`), e a de 500 mostra só o código da requisição;
  - as `rotas api` respondem JSON.
- **A segurança:** [`docs/seguranca.md`](docs/seguranca.md) percorre os
  128 itens do OWASP ASVS 4.0.3 nível 1. Para cada um, diz o que o
  framework faz e o teste que confere, ou se é da aplicação, da
  implantação. A suíte `t167_suite_de_seguranca` confere o XSS, o `privado`,
  o CSRF, o redirecionamento, a sessão, os cabeçalhos e as regras de
  compilação.
- **As dependências:** `scripts/auditoria.sh` confere o `Cargo.lock` contra as
  falhas conhecidas (RustSec). É com ele que todo programa compila.

## Os testes do programa (Fase 7, Fatia 7)

```sh
titan testar            # todos os de testes/
titan testar contas     # só os que têm "contas" no nome
```

Cada `testes/*.titan` é um módulo, e cada `function teste_x()` dele é um
teste. Uma função com outro nome é apoio, e outro arquivo de `testes/` pode
importá-la.

```titan
-- testes/loja.titan
import avaliacoes
import catalogo
import teste

function teste_avaliar()
    local p = catalogo.Produto.criar({nome = "Xícara", categoria = "cozinha", centavos = 3290, ...})
    local n = teste.navegador()
    local r = n:envia("/p/" .. p.id .. "/avaliar", {["nome"] = "Bia", ["nota"] = "9"})
    teste.igual(r.status, 422)
    teste.igual(avaliacoes.Avaliacao.contar(), 0)
end
```

- **Um processo por teste**, com um SQLite novo, já migrado, e uma pasta de
  arquivos só dele. O estado dos módulos, o cache e os limites começam do
  zero, e os testes rodam ao mesmo tempo. O banco dos testes é sempre o
  SQLite, também num programa que usa o Postgres em produção.
- **As conferências** dizem o arquivo, a linha e a diferença:
  `teste.igual(obtido, esperado)`, `teste.confere(condicao, "o porquê")`,
  `teste.contem(texto, parte)` e `teste.falha("...")`.
- **O navegador** pede as páginas ao programa sem abrir porta: `n:abre(caminho)`,
  `n:envia(caminho, campos)`, `n:envia_por("PUT", ...)`,
  `n:envia_json("POST", caminho, corpo)`,
  `n:envia_arquivo(caminho, campos, "foto", "testes/foto.png")`,
  `n:entra(u.id, u.versao_da_sessao)` e `n:cabecalho(nome, valor)`. A resposta
  tem `status`, `corpo`, `destino` (o redirecionamento, que ele não segue
  sozinho) e `erros`, por campo. O CSRF não é cobrado dos testes.
- `teste.campo(r.corpo, "passe")` é o valor de um campo do formulário da
  página. `teste.roda_tarefas()` roda o que está na fila. `teste.emails()` são
  os que saíram, com os `links` prontos para o `n:abre`.
- `titan gerar autenticacao` escreve também os testes das contas. A loja tem os
  dela em [`examples/web/loja/testes/`](examples/web/loja/testes/).

O `titan testar` e o `titan servir` compilam o programa sem otimizar e aos
pedaços: a loja recompila em cerca de 2 s. O `titan construir` faz o executável
de produção.

## Os geradores (Fase 7, Fatia 7)

O código que todo cadastro repete, escrito no projeto e do programa dali em
diante:

```sh
titan gerar autenticacao                                    # as contas (seção seguinte)
titan gerar recurso Categoria dono:contas.Usuario nome:string
titan gerar recurso Gasto dono:contas.Usuario descricao:string \
    'valor:decimal(12,2)' dia:data nota:texto:opcional categoria:categorias.Categoria
titan testar                                                # os testes vieram junto

titan gerar modelo Marca nome:string:unico                  # só o modelo e a migração
titan gerar controlador painel inicio mes                   # uma página por ação
titan gerar componente Contador inicial:integer --ilha      # template, CSS e estado no navegador
```

- **O recurso** é o módulo `gastos`, com o modelo, o record do formulário, os
  quatro templates, o CSS, a migração, os testes e a linha
  `recurso "/gastos" -> gastos` nas rotas. O nome do módulo é o plural do
  modelo; para outro, `--modulo despesas`.
- **`dono:contas.Usuario`** faz de cada registro o de quem o criou. Toda
  consulta começa pelo dono, e o registro de outra pessoa responde 404, como o
  que não existe. A categoria escolhida também é conferida: o número vem do
  navegador e pode ser o de outra pessoa. Sem `dono`, qualquer visitante lê e
  altera, e o gerador avisa.
- **Os tipos:** `string`, `texto` (longo), `integer`, `float`, `decimal`,
  `boolean`, `data`, `data_hora` e `modulo.Modelo`, com `:opcional` (ou `?`),
  `:unico` e `:indice`.
- **Tudo ou nada:** nenhum arquivo é sobrescrito. O gerador confere o programa
  inteiro depois de escrever e, se ele não compila, desfaz tudo.

## Contas, arquivos, tarefas e admin (Fase 7, Fatia 6)

```sh
titan gerar autenticacao   # src/contas.titan, os templates, as rotas, a migração e os testes
```

O módulo de contas é do projeto dali em diante: cadastro, entrar, sair,
trocar a senha, esqueci a senha, confirmar o e-mail, grupos e permissões. O
framework dá as peças.

```titan
rotas web
    usuario -> contas.atual
    admin "/admin" -> contas.e_admin          -- o admin de todos os modelos
    get "/p/{id}" -> detalhe                  -- u: contas.Usuario?  (com ou sem login)
    get "/pedidos" -> pedidos                 -- u: contas.Usuario   (sem login: /entrar)
    grupo "/fotos" com contas.exige_admin
        post "/{id}/trocar" -> fotos.troca
    end
end

tarefas
    avisa_pedido -> pedidos.avisa             -- tarefa("avisa_pedido", p.id)
    todo_dia "03:00" -> relatorios.fecha_o_dia
end

record NovaFoto
    foto: web.Arquivo  tamanho_maximo "5 MB", tipos "image/png", "image/jpeg"
end

function troca(id: integer, n: NovaFoto): web.Resposta
    local chave = arquivos.guarda(n.foto, "produtos")   -- some se a requisição falhar
    ...
```

- **O login pelo tipo** ([ADR 0053](docs/adr/0053-usuario-por-tipo-e-as-contas-no-programa.md)):
  a rota que recebe `u: contas.Usuario` exige login. Sem ele, 303 para
  `/entrar` na web, com a volta, e 401 na API.
- **Senha, token e limite** ([ADR 0052](docs/adr/0052-senha-token-limite-e-o-login-na-sessao.md)):
  argon2id, a recusa das senhas mais usadas, links assinados, o limite de
  tentativas, e a sessão revogada ao trocar a senha.
- **Arquivos** ([ADR 0054](docs/adr/0054-upload-e-armazenamento.md)): o tipo é o
  dos bytes, conferido no navegador e no servidor. Ficam numa pasta ou num S3
  (`TITAN_ARQUIVOS`), e nada enviado roda no navegador de quem abre.
- **E-mail** ([ADR 0055](docs/adr/0055-saida-para-a-rede-e-email.md)):
  `email.envia({...})` por SMTP, só com TLS.
- **Tarefas e agendador** ([ADR 0056](docs/adr/0056-tarefas-e-agendador-no-banco.md)):
  a fila fica no banco do programa, e a tarefa só existe se a requisição der
  certo. Rodam no servidor ou em `./app trabalhar`.
- **Cache** ([ADR 0057](docs/adr/0057-cache-em-memoria.md)): `cache.guarda(chave,
  valor, segundos)`, na memória do processo.
- **O admin** ([ADR 0058](docs/adr/0058-admin-gerado-em-titan.md)): lista com
  busca e filtros, edição com as regras do modelo, e nada do que é `privado`.
- **Idiomas** ([ADR 0059](docs/adr/0059-traducoes-conferidas-na-compilacao.md)):
  `traducoes/<idioma>.toml` e `t("chave", {...})`. A tradução que falta não
  compila.
- **OIDC** ([ADR 0060](docs/adr/0060-login-por-oidc.md)): o login por um
  Keycloak, com `oidc.inicia` e `oidc.conclui`.

As variáveis do servidor desta fatia:

| Variável | Para quê | Sem ela |
|:--|:--|:--|
| `TITAN_SEGREDO` | a chave da sessão e dos links assinados | uma chave nova a cada início, com aviso |
| `TITAN_URL` | o endereço público, que começa os links dos e-mails | só sobe ouvindo na própria máquina |
| `TITAN_PROXIES` | as faixas dos proxies em cujo `X-Forwarded-For` se confia | vale o endereço da conexão |
| `TITAN_SESSAO_MINUTOS`, `_LEMBRAR_DIAS`, `_MAXIMO_DIAS` | quanto dura a sessão | 120, 30 e 30 |
| `TITAN_ARQUIVOS` | `disco:/pasta` ou `s3://balde?endpoint=...` | o programa que guarda arquivos não sobe |
| `TITAN_S3_CHAVE`, `TITAN_S3_SEGREDO` | o acesso ao S3 | |
| `TITAN_SMTP_URL`, `TITAN_EMAIL_DE` | por onde e em nome de quem o e-mail sai (`log:` escreve no log) | o programa que manda e-mail não sobe |
| `TITAN_TRABALHADORES` | quantas tarefas ao mesmo tempo no servidor (0 só enfileira) | 1 |
| `TITAN_FUSO` | a hora do `todo_dia` | UTC |
| `TITAN_CACHE_MB` | o teto do cache (0 desliga) | 64 |
| `TITAN_OIDC_NOME_SEGREDO` | o segredo do provedor `[web.oidc.nome]` | vale como cliente público, só com o PKCE |

## Pôr no ar (Fase 7, Fatia 7)

```sh
titan gerar implantacao    # Dockerfile, .dockerignore e stack.yml
titan construir
docker build -t loja:1 .
docker stack deploy -c stack.yml loja
```

O alvo é um Docker Swarm atrás de um Traefik que já está no ar. O `stack.yml`
sai com o que o programa usa (o banco, os arquivos, o e-mail, o OIDC), e o
começo dele lista as variáveis a preencher: sem uma delas, o `docker stack
deploy` para e diz qual falta. Os três arquivos são do projeto dali em diante.

- **A imagem** leva só o executável, sem compilador nem shell, e roda sem ser
  root, com o sistema de arquivos só de leitura.
- **O banco:** `--banco postgres|mysql|sqlite`, entre os do `[web] bancos`. Os
  dois primeiros sobem num serviço da própria stack. O backup é por sua conta.
- **A atualização não derruba requisição:** a réplica nova sobe antes de a
  velha sair, e a versão que não fica de pé é desfeita pelo Swarm. Com SQLite
  há uma réplica só.
- **As migrações rodam ao subir** (`TITAN_MIGRAR=1`), uma réplica por vez, com
  a versão velha ainda atendendo. Por isso, apague uma coluna só na versão
  seguinte à que parou de usá-la.

Todo servidor responde a duas perguntas, sem sessão e fora do log:

| Endereço | 200 quando | Para quê |
|:--|:--|:--|
| `/_titan/saude` | o processo está de pé | reiniciar o que travou |
| `/_titan/pronto` | o banco responde e ele não está parando | mandar ou não requisições |

`./app saude` confere o próprio servidor e sai com 0 ou 1: é o `HEALTHCHECK` de
uma imagem sem `curl`.

| Variável | Para quê | Sem ela |
|:--|:--|:--|
| `TITAN_MIGRAR` | `1` aplica ao subir as migrações que faltam | com migração pendente, não sobe |
| `TITAN_ESPERA_AO_PARAR` | quantos segundos (até 300) segue atendendo depois da ordem de parar, já fora do `/_titan/pronto` | 0 |
| `TITAN_DOCS` | `0` tira do ar o `/docs` e o `/openapi.json` | no ar |

A mesma API foi medida em Titan, Laravel, Django e FastAPI, com o mesmo
Postgres e 1 núcleo para cada um: os números, as versões e as ressalvas estão em
[`e2e/comparacao`](e2e/comparacao/README.md).

Um site inteiro, do cadastro à implantação, está em
[`examples/web/financas`](examples/web/financas/README.md): finanças pessoais,
com recibos, categorias e painel.

## O que não está implementado ainda

Ficam para fases futuras (veja o roadmap no [`PRD.md`](PRD.md)):

- `local m = import "data"` (a forma do original).
- **O pipeline auto-hospedado cobre um subconjunto, não a linguagem inteira.**
  `selfhost/lexer.titan`, `parser.titan` e `checker.titan` leem e checam o que
  os `examples/*.titan` usam — funções, `local`, `return`, `if`/`while`/`for`,
  atribuição, chamadas, record, array e map —, e não as 4498 linhas de
  `crates/titanc/src/checker.rs`. Ficam de fora, entre outros, `enum`/`match`,
  `repeat`/`until`, `continue`, `foreign function` e float. O compilador que
  compila é o `titanc`; o pipeline em Titan é a prova de que a linguagem já
  comporta escrevê-lo.
- `titan-crypto`, `titan-ai` (fases 3b/3c).

Qualquer construção fora desse subconjunto é rejeitada pelo `checker` (ou
pelo `parser`, quando a sintaxe já é o problema) com uma mensagem de erro em
português, nunca com um panic.

## Estrutura do workspace

```
titan-rust/
├── crates/
│   ├── titanc/          # o compilador como lib + bin: lexer, parser, checker, codegen, driver, CLI
│   ├── titan-runtime/   # runtime (print, concat, erros, executor, validação) chamado pelo Rust gerado
│   ├── titan-data/      # capability `data`: leitura de CSV e agregações sobre Polars
│   ├── titan-gpu/       # executor OpenCL do `data` (o cudf reescrito em Rust; ADR 0028)
│   ├── titan-texto/     # capability `texto`: acesso a texto por byte
│   ├── titan-io/        # capability `io`: leitura de arquivo
│   ├── titan-tempo/     # capability `tempo`: esperar (assíncrona) e duracao_ms
│   ├── titan-json/      # capability `json`: codifica/decodifica sobre serde
│   ├── titan-cliente/   # runtime JS (módulos ES) do alvo `--alvo js`, testes `node --test` e oráculos
│   ├── titan-web/       # capability `web` e runtime do servidor gerado (axum), `/docs`
│   ├── titan-db/        # o runtime do banco (sqlx): consultas, Active Record, transação, migrações, fila
│   ├── titan-esquema/   # esquema, diferença, TOML e DDL das migrações, sem conexão
│   ├── titan-contas/    # capabilities `senha`, `token` e `limite`
│   ├── titan-arquivos/  # capability `arquivos`: disco ou S3
│   ├── titan-email/     # capability `email`: SMTP
│   ├── titan-tarefas/   # os trabalhadores da fila e o agendador
│   ├── titan-oidc/      # capability `oidc`: o login por um provedor
│   ├── titan-rede/      # o TLS e o HTTP de saída das três acima (não é capability)
│   ├── titan-teste/     # capability `teste` e o corredor do `titan testar`
│   ├── titan-cli/       # a CLI `titan`: novo, construir, rotas, servir, testar, migracao, gerar
│   └── titan-lsp/       # language server: diagnósticos, hover, go-to-definition, autocomplete
├── editors/
│   └── vscode/          # extensão mínima: realce de sintaxe + cliente do titan-lsp
├── examples/
│   ├── hello.titan
│   ├── nucleo.titan
│   ├── compostos.titan
│   ├── dados.titan
│   ├── lexer.titan      # registro histórico da Fase 4 — não é "consertado"
│   ├── vendas.csv
│   ├── web/tarefas/     # API de tarefas do Titan Web (rotas, recurso, middleware, estado)
│   └── web/loja/        # a loja: telas, ilha, modelo, contas, admin e fotos num SQLite
├── scripts/
│   ├── auditoria.sh         # as dependências contra as falhas conhecidas (RustSec)
│   ├── testes-bancos.sh     # a matriz dos três bancos no servidor de homologação
│   └── testes-integracao.sh # a integração do titanc em quatro fatias
├── e2e/navegador/       # o Playwright da loja, rodado no servidor de homologação
├── selfhost/            # o titanc escrito em Titan: projeto multi-módulo
│   ├── titan.toml       # manifesto: nome → caminho de cada módulo
│   ├── ast.titan        # a AST do Titan em Titan, sobre tipos soma
│   ├── lexer.titan      # o lexer, no idioma da Fase 5
│   ├── parser.titan     # descida recursiva produzindo a AST acima
│   ├── checker.titan    # a análise semântica: symtab em pilha, duas passadas
│   └── main.titan       # amarra as três peças e imprime a AST tipada
├── docs/
│   ├── arquitetura.md
│   └── adr/
└── build/                # gerado pelo titanc, não versionado
```
