# Arquitetura

## O pipeline

```mermaid
flowchart LR
    src[".titan\n(fonte)"] --> lexer["lexer.rs\nTokens"]
    lexer --> parser["parser.rs\nAST\n(ast.rs)"]
    parser --> checker["checker.rs\nAST tipada"]
    checker --> codegen["codegen.rs\nRust legível"]
    codegen --> driver["driver.rs"]
    checker -->|--alvo js/ambos| js["js/mod.rs\nmódulos ES"]
    js --> driver
    driver -->|escreve| cliente["build/&lt;nome&gt;/cliente/\nsrc/*.js + package.json"]
    cliente_rt["titan-cliente\n(runtime JS:\nnucleo, validacao, texto,\nio, tempo, json, codifica,\ncomponente, props, tela, ilha)"] -.copiado para src/titan/.-> cliente
    driver -->|escreve| proj["build/&lt;nome&gt;/\nsrc/main.rs + Cargo.toml"]
    proj -->|cargo build --release| bin["build/&lt;nome&gt;/target/release/&lt;nome&gt;"]
    bin -->|copia| out["./&lt;nome&gt;\n(executável final)"]

    rt["titan-runtime\n(print, concat)"] -.link em tempo de build.-> proj
    data["titan-data\n(import data:\nCSV + agregações\nsobre Polars)"] -.link só se houver `import`.-> proj
    gpu["titan-gpu\n(feature gpu, titanc --gpu:\nplano do Polars → OpenCL)"] -.só com --gpu.-> data
    texto["titan-texto\n(import texto:\nbyte/sub/tamanho)"] -.link só se houver `import`.-> proj
    io["titan-io\n(import io:\nler_arquivo)"] -.link só se houver `import`.-> proj
    tempo["titan-tempo\n(import tempo:\nesperar/duracao_ms)"] -.link só se houver `import`.-> proj
    json["titan-json\n(import json:\ncodifica/decodifica)"] -.link só se houver `import`.-> proj
    efeitos["efeitos.rs\n(async/falível\ninferidos)"] -.chamado no fim do.-> checker
    regras["regras.rs\n(regras de\nvalidação)"] -.chamado pelo.-> checker

    checker -.também consumido por.-> lsp["titan-lsp\n(2º consumidor do pipeline)"]
    lexer -.também consumido por.-> lsp
    parser -.também consumido por.-> lsp
    lsp -->|publishDiagnostics/hover/\ncompletion, nunca cargo| editor["VS Code\n(editors/vscode)"]
```

Cada seta sólida é uma função pura de um módulo para o próximo — `lex(&str) ->
Vec<Token>`, `parse(&[Token]) -> Program`, `check(&Program) -> TypedProgram`,
`generate(&TypedProgram) -> String` — orquestradas por `driver::compile`, que é
quem lê o arquivo, grava `build/<nome>/`, invoca o `cargo` como subprocesso e
copia o binário final. `main.rs` só faz parsing de argumentos da CLI e chama
`driver::compile`.

O segundo alvo sai do mesmo `TypedProgram`: `js::gerar_modulos` devolve um
módulo ES por módulo Titan, e o driver os grava em `build/<nome>/cliente/src/`
junto do runtime `titan-cliente`, sem `cargo` (`--alvo js`) ou antes dele
(`--alvo ambos`). Veja "O alvo JavaScript" abaixo.

## O LSP como segundo consumidor do pipeline

Desde a Fase 4, `lex`/`parse`/`check` têm dois consumidores. O binário
`titanc` (via `driver::compile`) roda o pipeline inteiro até `codegen` e
`cargo build`. O `titan-lsp` (`crates/titan-lsp`) roda só até `check`, sobre o
buffer do editor em memória, a cada `didOpen`/`didChange`, e **nunca invoca o
`cargo`** — é o que torna o diagnóstico instantâneo em vez de levar o tempo de
uma build completa. Isso só foi possível reusar porque as quatro etapas já
eram funções puras e porque `titanc` virou biblioteca (`crates/titanc/src/
lib.rs`, T47) — antes disso, os módulos eram privados a um binário e nada
fora dele podia chamá-los ([ADR 0018](adr/0018-titanc-lib-lsp-reusa-pipeline.md)).

O LSP soma `tower-lsp` + `tokio` + `serde_json` como dependências do
**workspace do compilador**, isoladas do `Cargo.toml` gerado por programa —
`collect_deps` (`driver.rs`) só itera capabilities importadas, e `titan-lsp`
não é uma capability ([ADR 0019](adr/0019-lsp-tower-lsp-deps-isoladas.md)).
A extensão VS Code em `editors/vscode/` é o único cliente desta fase.

Desde a T191 ele analisa o programa inteiro, e não um arquivo: veja "Testes,
geradores, editor e produção" abaixo.

Todo erro em qualquer etapa (léxico, sintático, de tipo, de I/O, ou falha do
próprio `cargo build`) vira uma variante de `Result`/enum de erro com posição
e mensagem em português — nunca um `panic!`. Isso é deliberado: um compilador
que "quebra" ao ver uma construção não suportada é pior que um que recusa com
uma mensagem clara.

## Por que o backend do Titan não foi reaproveitado

O Titan original (`titan/titan-compiler/coder.lua`, 3182 linhas) gera **C**, e
não C portável qualquer: gera C fortemente acoplado à API **interna** do Lua
5.3. Alguns exemplos do acoplamento:

- `String` no Titan vira `TString*` — a struct interna de strings do Lua,
  gerenciada pelo GC do Lua.
- `Array` vira `Table*` — a mesma struct usada para tabelas Lua.
- **Toda** função gerada recebe um `lua_State *L` como parâmetro implícito,
  porque qualquer alocação passa pelo alocador/GC do Lua.

Não existe uma camada intermediária nesse C que separe "a lógica do programa"
de "como o Lua representa valores na memória" — as duas coisas estão
entrelaçadas em cada linha. Trocar o alvo de C-acoplado-ao-Lua para Rust não é
uma tradução mecânica de sintaxe: é escrever um backend inteiro do zero, para
um modelo de memória completamente diferente (ownership/borrow em vez de GC).
Na prática, a fração reaproveitável desse arquivo para um alvo Rust é ~0%.

Some a isso uma barreira prática: o toolchain do Titan (Lua 5.3.5 + LuaRocks)
não está disponível nesta máquina, então nem seria possível iterar sobre o
compilador original mesmo se o backend fosse portável.

**O que *foi* reaproveitado**, então, é o *desenho*, não o código:

| Etapa do Titan (Lua) | Equivalente aqui (Rust) | O que foi herdado |
|---|---|---|
| `lexer.lua` (LPeg) | `lexer.rs` (varredura manual) | conjunto de tokens, regras de literais/comentários |
| `parser.lua` (PEG) | `parser.rs` (descida recursiva) | gramática, precedência, nomes de nó |
| `ast.lua` | `ast.rs` | os mesmos nomes de variante (`ExpString`, `StatCall`, `TopLevelFunc`...) |
| `types.lua` | `types.rs` | as mesmas variantes de tipo e a relação `compatible` (gradual typing) |
| `checker.lua` + `symtab.lua` | `checker.rs` | duas passadas (assinaturas → corpos), pilha de escopos |
| `coder.lua` | `codegen.rs` | **nada do código** — só a ideia de "uma função por variante de nó" |

Manter os mesmos nomes de nó da AST entre os dois projetos é intencional: o
Titan original continua servindo como referência viva sempre que uma dúvida
de comportamento aparece (por exemplo, "o que `checker.lua:1593` faz quando
`main` tem assinatura errada?").

## Modelo de tipos do código gerado

O mapeamento Titan → Rust está isolado em duas funções de
`crates/titanc/src/codegen.rs` (`rust_type_name` e `rust_param_type_name`),
de propósito — desde a Fase 0 essas duas funções foram desenhadas para conter
qualquer troca de modelo de memória sem se espalhar pelo resto do codegen. A
Fase 2 (arrays, maps, records) foi onde essa escolha deixou de poder ser
adiada; o modelo escolhido é **semântica de valor com `clone()`**, sem
`Rc<RefCell<...>>`, sem arena, sem GC — ver
[ADR 0006](adr/0006-semantica-de-valor-clone-na-atribuicao.md).

| Titan | Rust |
|---|---|
| `integer` | `i64` |
| `float` | `f64` |
| `boolean` | `bool` |
| `string` (qualquer posição) | `String` |
| `nil` (retorno) | `()` |
| N>1 retornos (T66) | tupla `(T1, T2, ...)`, montada só na assinatura e no `return` |
| `{T}` (array) | `Vec<T>` |
| `{K: V}` (map) | `std::collections::HashMap<K, V>` |
| `record Nome` | `struct Nome` própria, `#[derive(Clone, Debug, PartialEq)]` |
| `{string}` (parâmetro de `main`) | `&mut Vec<String>` |
| parâmetro de função de tipo composto | `&mut T` (array/map/record/opaco) |
| tipo opaco de capability (`data.DataFrame`) | caminho Rust do runtime (`titan_data::DataFrame`), `#[derive(Clone)]` obrigatório — [ADR 0013](adr/0013-tipo-opaco-composto-por-heranca.md) |

`print` e `concat` (suporte ao operador `..`) não são geradas pelo compilador
— vêm de `titan-runtime`, um crate Rust comum, referenciado por caminho
absoluto no `Cargo.toml` gerado. O Titan original **não tem `print`**; aqui
ela é stdlib, não palavra-chave. A partir da Fase 2, o `titan-runtime` também
fornece a indexação checada de arrays e maps (`array_get`, `array_get_mut`,
`array_set`, `map_get`) — toda leitura/escrita fora da faixa aborta com
mensagem em português em vez de produzir um valor `T?` como no original (ver
[ADR 0008](adr/0008-indexacao-checada-e-variancia-invariante.md)).

**Cópia vs. referência**, resumido (detalhado nos ADRs 0006–0009):

- `local b = a` com `a` composto → `let b = a.clone();` (cada variável é dona
  da sua cópia).
- `f(a)` com `a` composto → o parâmetro correspondente é `&mut T`; a função
  enxerga e pode mutar o mesmo valor do chamador (preserva o idioma in-place
  de `selection_sort.titan`).
- `string` segue a mesma regra de clone que os demais compostos desde a
  Fase 2 — não há mais distinção entre string "literal" e "computada" no
  codegen ([ADR 0010](adr/0010-string-sempre-string.md)).

## Capability runtimes (`import`, módulos, tipos opacos)

A Fase 3 acrescenta um mecanismo para trazer funcionalidade de um crate Rust
externo ao `titan-runtime` para dentro de um programa Titan, sem exigir FFI
do usuário: `import data` (declaração de topo,
[ADR 0011](adr/0011-import-como-acucar-sintatico.md)) declara `data` como um
módulo — `SymbolKind::Module`, não um `Type`
([ADR 0012](adr/0012-modulo-como-symbolkind-nao-tipo.md)) — cujos membros
(`data.read_csv`, `data.DataFrame`) são resolvidos contra uma tabela de
capabilities (`capabilities.rs`), a fonte única de verdade que o checker, o
codegen e o `driver.rs` consultam para saber, respectivamente, o tipo de
retorno de uma função de módulo, o caminho Rust a emitir, e qual crate
entra como dependência do projeto gerado.

Um tipo exportado por um módulo (`data.DataFrame`) é opaco
(`Type::Opaque`): o programa Titan carrega e passa adiante, mas não
inspeciona os campos. `Opaque` entra no mesmo grupo de `Array`/`Map`/`Record`
em `is_composite` — herda `&mut` em parâmetro de função e receptor de método
sem exigir código novo no checker, ao custo de exigir `Clone` de todo tipo
de runtime usado dessa forma
([ADR 0013](adr/0013-tipo-opaco-composto-por-heranca.md)). O método se chama
com `.` (a forma preferida) ou com `:` — `df.soma("valor")` é açúcar de
`data.soma(df, "valor")`, resolvido pelo checker ao ver que a base tem
`Type::Opaque`
([ADR 0014](adr/0014-metodo-com-ponto-nao-dois-pontos.md), revisado na T72).
Desde a T115, record do usuário também tem métodos (veja "A base do Titan
Web" abaixo).

`titan-data` é a primeira capability implementada sobre esse mecanismo:
leitura de CSV e agregações sobre Polars, com a ressalva de que Polars é
**detalhe interno** — o programa Titan só enxerga a API `data.*`, nunca um
tipo do crate `polars` diretamente
([ADR 0015](adr/0015-api-data-como-contrato-backend-trocavel.md)). Isso tem
um custo mensurável: um programa com `import data` leva **~2min de build** e
deixa **~3GB** em `build/<nome>/target/`, porque o `titanc` gera um projeto
Cargo por programa. `collect_deps` (`driver.rs`) só inclui `titan-data` nas
dependências do `Cargo.toml` gerado quando o programa de fato importa
`data` — o `Cargo.toml` gerado não tem mais uma lista fixa de dependências;
é montado por módulo importado, e um programa sem `import` nunca paga esse
custo.

Na Fase 6 o backend do `data` passou a ser o fork do Polars ao lado do
repositório, com o toolchain fixado em Rust 1.99.0
([ADR 0027](adr/0027-toolchain-fixado-e-polars-por-fork.md)), e ganhou um
executor de GPU opcional, o `titan-gpu`
([ADR 0028](adr/0028-titan-gpu-cudf-reescrito-em-rust-sobre-opencl.md)):

```mermaid
flowchart LR
    q["data.soma(df, n)"] --> lf["LazyFrame\nselect(col(n).sum())"]
    lf --> opt["otimizador do Polars"]
    opt -->|_collect_post_opt| tr["engine/traduz.rs\nIR → Plano"]
    tr -->|nó não suportado| cpu["executor do Polars (CPU)"]
    tr -->|plano inteiro suportado| ex["engine/executa.rs"]
    ex --> col["column.rs\nSeries → Column\n(dados + máscara)"]
    col --> k["ops/*.rs\nkernels OpenCL C"]
    k --> ffi["sys.rs → compute_c.h\nOpenCL::Compute"]
    ex -->|DataFrameScan com o resultado| cpu
```

O tradutor é tudo-ou-nada: um nó ou expressão que a GPU não sabe executar
manda a consulta inteira para a CPU. Quando a tradução dá certo, a raiz do
plano vira um `DataFrameScan` com o resultado já calculado, e o executor do
Polars só o devolve. O motor é escolhido por `TITAN_DATA_ENGINE`
(`cpu`/`gpu`/`auto`).

Os módulos do `titan-gpu`:

| Módulo | Papel | Contraparte no ecossistema CUDA |
|---|---|---|
| `sys`, `device` | FFI e wrappers seguros da `OpenCL::Compute` | — |
| `column`, `residencia` | colunas com máscara (numéricas, bool, texto), cache entre consultas | `cudf::column`, RMM |
| `expr` | árvore de expressões → kernel único | jitify + `cudf::transform` |
| `ops::reducao` | soma/média/mín/máx com nulos e NaN | `cudf::reduce`, CUB |
| `ops::reorganiza`, `ops::ordena` | gather, máscara booleana, sort estável multi-chave | `cudf::gather`, `cudf::sorted_order` |
| `ops::agrupa`, `ops::junta` | group_by, join e unique por ordenação | `cudf::groupby`, `cudf::*_join` |
| `ndarray` | vetores e matrizes, `matmul` | CuPy / cuBLAS (subconjunto) |
| `engine` | IR do Polars → plano → execução, fallback tudo-ou-nada | `cudf_polars` |

A Fase 4 soma duas capabilities mais leves, no mesmo molde (crate próprio,
entrada em `capabilities.rs`, sem tocar checker/codegen), sob o mesmo
`collect_deps`:

- **`texto`** (`import texto`, `crates/titan-texto`): acesso a texto por
  byte — `byte`, `sub`, `para_inteiro`, `de_inteiro`, `tamanho`. Escolhida em
  vez de builtins globais ou `s[i]`
  ([ADR 0016](adr/0016-acesso-a-texto-por-capability.md)). Pura — nenhuma
  chamada de sistema. A T198 somou as do texto inteiro (`contem`, `troca`,
  `divide`, `sem_acentos`...), iguais nos dois alvos: a tabela de acentos do
  `texto.js` é comparada com a do Rust num teste.
- **`io`** (`import io`, `crates/titan-io`): `ler_arquivo(caminho): string`,
  o mínimo para um programa Titan alcançar o próprio fonte. Ao contrário de
  `texto`, toca o sistema — a separação entre as duas capabilities é
  deliberada (decisão 3 do PRD.md, Fase 4).

Juntas, `texto` e `io` são o que torna `examples/lexer.titan` (T56) possível
— um lexer, escrito em Titan, que lê um `.titan` do disco e avança sobre seus
bytes. Self-hosting é entregue por etapas: só o lexer nesta fase, parser e
checker auto-hospedados ficam para a Fase 5
([ADR 0020](adr/0020-self-hosting-por-etapas.md)).

A Fase 4 também acrescenta `break` (T55) — o único item da fase que toca o
compilador central, não o mecanismo de capability. `StatBreak` é o primeiro
nó de AST realmente novo do projeto (nas fases anteriores `ast.rs` já vinha
completa); `continue` fica deliberadamente de fora, porque o `for` numérico é
desaçucarado para `while` com o incremento no fim do corpo
([ADR 0004](adr/0004-for-desacucarado-para-while.md)) e um `continue`
pularia esse incremento, travando o laço
([ADR 0017](adr/0017-break-sim-continue-nao.md)).

> A Fase 5 volta atrás nesse ponto: a T62 troca o template do `for` por um
> `loop` com o incremento no **topo**
> ([ADR 0022](adr/0022-for-como-loop-com-incremento-no-topo.md), que supera o
> 0004), removendo o impeditivo que mantinha o `continue` fora da linguagem;
> a T63 então o acrescenta, com `StatContinue` e o mesmo desenho de `break`
> em cada camada — parser, checker (a mesma checagem de profundidade de laço)
> e um `continue;` sem label no codegen
> ([ADR 0023](adr/0023-continue-entra-com-o-incremento-no-topo.md), que supera
> o "não" do 0017). A T64 fecha a família dos laços com `repeat`/`until`, o
> nó que `ast.rs` carregava desde a Fase 0 sem nunca ter sido construído:
> `loop { corpo; if cond { break; } }` no Rust gerado, e o `until` enxergando
> os `local` do corpo como em Lua — o que obriga o checker a fechar o escopo
> do bloco **depois** de tipar a condição, invertendo a ordem natural de
> `open_block`/`close_block`.

## A base do Titan Web (Fase 7, Fatia 0)

A Fatia 0 (T115–T118) não acrescenta etapa ao pipeline. Ela acrescenta duas
análises ao checker e uma tabela ao codegen. A ordem dentro de
`checker::run` passou a ser:

1. **imports**, antes de tudo, porque o campo de um record pode ter o tipo de
   outro módulo (`itens: {modelos.Item}`);
2. **records e enums**, em ordem topológica que segue também os nomes dentro
   de compostos. Aqui entram as **regras de validação**: `regras.rs` confere
   cada regra contra o tipo do campo, o checker decide em ponto fixo quais
   records têm `validar()` (regra própria ou record validável aninhado) e
   registra esse método
   ([ADR 0035](adr/0035-regras-de-validacao-nos-campos.md));
3. **assinaturas** de funções e de métodos de record (`function R:m()`,
   [ADR 0032](adr/0032-metodos-em-record.md));
4. **corpos**;
5. **efeitos**: `efeitos.rs` monta o grafo de chamadas do módulo tipado,
   separa os componentes fortemente conexos e propaga `assincrono` e
   `falivel` dos chamados para quem chama
   ([ADR 0033](adr/0033-efeitos-inferidos-assincrono-e-falivel.md)).

Entre módulos, tudo atravessa pelo `ModuloExportado`, que ganhou os
`metodos` (com os efeitos de cada um), os `efeitos` das funções e as `regras`
dos records (o importador precisa do `padrao` para preencher um literal).

No codegen:

- a `TabelaDeEfeitos` de todos os módulos decide, em cada chamada, se entra
  `.await`, `Box::pin(..).await` (chamada assíncrona dentro do mesmo ciclo) ou
  `?`;
- o `impl R` reúne os métodos, o `titan_validar` e as funções
  `titan_padrao_<campo>` do `serde`;
- as `derive` do `serde` entram só quando o programa chama `json.*`
  ([ADR 0034](adr/0034-json-por-capability-com-as.md)).

O `driver` liga duas features do `titan-runtime` só quando são usadas:
`assincrono` (o executor tokio, quando a `main` é assíncrona) e `regex`
(quando algum record usa `formato "..."`). A regra de sempre vale aqui
também: um programa que não usa nada disso gera o Rust de antes, byte a
byte. A regressão confere isso nos `examples/` e no `selfhost/`.

## O alvo JavaScript (Fase 7, Fatia 1)

[ADR 0036](adr/0036-alvo-javascript-com-paridade-por-oraculo.md). O
backend mora em `crates/titanc/src/js/mod.rs` e segue o desenho do
`codegen.rs`: uma função por forma de nó, com a semântica decidida pelo
checker e só traduzida aqui.

- **Mapeamento:**
  - integer e float viram `Number`, e o integer é conferido pelo runtime em
    ±(2^53 − 1);
  - array vira `Array`, map vira `Map`, e `T?` vira `null`;
  - record e enum viram classes, com os métodos `static` e, se o programa
    usa `json`, um `static $json` com a forma do tipo;
  - a cópia entra onde o Rust clona (`precisa_clone`).
- **Efeitos:** o mesmo grafo do `efeitos.rs`, de modo que `assincrono` vira
  `async`/`await` e `falivel` vira a exceção `ErroTitan`. O `executar` do
  runtime transforma essa exceção em stderr e código 1.
- **Módulos:** os imports do código gerado são:
  - `$` para o núcleo e `$v` para a validação;
  - `$c_<cap>` para as capabilities e `$m_<mod>` para os módulos do
    usuário;
  - as classes de outros módulos, importadas por nome.
- **Capabilities:** `confere_capability` recusa `io` no navegador e `data` em
  qualquer plataforma JS, uma vez por módulo, antes de gravar qualquer coisa.
- **Paridade:** o runtime JS reproduz o Rust até nas mensagens. O
  `json.js`, por exemplo, é um porte do `serde_json` 1.0.157 (versão fixada
  no `titan-json`). Os testes de integração rodam os exemplos e o
  `titanself` nos dois alvos, e os oráculos de
  `crates/titan-cliente/oraculo/` cobrem os casos de borda: milhares de
  entradas JSON e centenas de mutantes do selfhost.

## O servidor gerado (Fase 7, Fatia 2)

ADRs [0037](adr/0037-variaveis-de-modulo-e-efeito-estado.md) a
[0040](adr/0040-cli-titan-e-build-compartilhado.md).

```
.titan ──► parser (TopLevelRotas) ──► checker/rotas.rs ──► TypedTopLevel::Rotas
                                          │                 (tabela plana de RotaChecada)
                                          ▼
                     codegen/servidor.rs ─┬─► mod titan_servidor { app(), TABELA, OPENAPI, rota_i }
                     codegen/openapi.rs ──┘   fn main → titan_web::iniciar / rotas / openapi
                                          │
                                          ▼
                     crates/titan-web: Pedido (extrator), responde, protegido,
                     com_estado, middlewares padrão, /_titan/saude, /docs
```

- **`checker/rotas.rs`** transforma as declarações `rotas` do módulo
  principal numa tabela plana: método, caminho completo (prefixos somados),
  middlewares na ordem em que rodam, o controlador resolvido e, para cada
  parâmetro, a `Origem` (caminho, requisição, corpo, record da query, query).
  O retorno vira um `RetornoDeRota`. Os conflitos (rota repetida, nomes de
  parâmetro diferentes na mesma forma, caminhos reservados) são conferidos
  sobre essa tabela.
- **`codegen/servidor.rs`** emite um handler axum por rota, na ordem:
  middlewares, parâmetros (cada erro com o seu status), `validar()` do
  record, a chamada protegida e a conversão do retorno. Com o efeito
  `estado`, a chamada passa por `titan_web::com_estado`, que trava o
  `Estado`, roda sobre uma cópia e a descarta se houver erro.
- **`codegen/openapi.rs`** lê a mesma tabela e os records/enums do programa e
  escreve o documento como texto, embutido no binário (`OPENAPI`).
- **Erro de runtime numa requisição:** o `titan_runtime::abortar` em modo
  servidor sobe como panic com `ErroDeExecucao`; o `protegido` o apanha e
  responde 500. As capabilities (`io`, `texto`, `json`, `data`) abortam por
  ele, e por isso nenhuma derruba o servidor.
- **`titan-cli`** usa o `titanc` como biblioteca: `rotas` só resolve e checa
  (`driver::tabela_de_rotas`); `construir` e `servir` chamam o
  `driver::compile` com `TITAN_TARGET_DIR`, que o driver passa ao `cargo`
  como `CARGO_TARGET_DIR`. O binário final é trocado por `rename`, porque o
  antigo pode estar rodando.

## Componentes, telas e o cliente (Fase 7, Fatia 3)

ADRs [0041](adr/0041-componentes-e-templates-desacucarados.md) a
[0044](adr/0044-css-com-escopo-e-o-build-do-cliente.md).

```
componente + .html ──► parser/componente.rs + visao.rs ──► Titan comum:
                       record X, XInstancia, métodos, titan_visao, titan_render_x
                                          │
          ┌───────────────────────────────┴───────────────────────────────┐
          ▼                                                               ▼
  codegen Rust (servidor)                                js/fatia.rs ──► js/mod.rs (gerar_cliente)
  rota `como tela` → titan_web::tela                     só o que telas e ilhas alcançam
  componente → titan_web::pagina                                          │
          │                                     .css ──► estilo.rs (lightningcss, escopo)
          │                                                               │
          │                                       dist.rs: oxc, hash, importmap, sha256,
          │                                       modulepreload, manifesto.json
          ▼                                                               │
  TITAN_CLIENTE (titan_web::Cliente) ◄── include_str!/include_bytes! ─────┘ + publico/
  /_titan/* (hash: immutable; simples: ETag) e /publico/*
```

- **`parser/componente.rs` e `visao.rs`** desaçucaram o componente e o
  template em Titan comum (ADR 0041). O render do servidor e o do navegador
  são o mesmo código. `visao::expande` também marca os componentes com
  evento (`interativo`), registra cada `<Componente>` usado (`usos`, para a
  regra das ilhas e as raízes do cliente) e lê o CSS de cada `estilo`.
- **`checker/rotas.rs`** classifica o retorno `Componente` (com o render) e
  confere `como tela`.
- **`codegen/servidor.rs`** desenha dentro da proteção da requisição e
  converte com `titan_web::pagina` (o `<link>` do CSS e o importmap no
  `<head>` de um documento) ou `titan_web::tela` (mais o envelope, o
  `tela.js` com hash e as pré-cargas). Todo servidor serve `/_titan/` e
  `/publico/` a partir do `crate::TITAN_CLIENTE`.
- **`driver.rs`:**
  - as raízes do cliente são as telas e as ilhas;
  - `js::fatia` corta o programa no que elas alcançam;
  - `estilo_do_cliente` junta o CSS;
  - `dist::monta` produz o `dist/`;
  - `ler_publico` lê o `publico/`;
  - `gravar_cliente` grava `src/` (legível) e `dist/`.
- **`titan-cliente`:**
  - `componente.js`: `montar`, `aplica`/`morfa` e `abrir` (ADR 0042);
  - `props.js`: as props pelos descritores, sem o `json.js`;
  - `tela.js`: o envelope, a Navigation API e a View Transition;
  - `ilha.js`: o elemento `titan-ilha` e os gatilhos (ADR 0043).
- **Testes de navegador:** `e2e/navegador/rodar.sh` leva a loja de exemplo
  ao 192.168.18.10 e roda o Playwright num container de lá.

## Modelos, banco e migrações (Fase 7, Fatia 4)

ADRs [0045](adr/0045-decimal-e-datas.md) a
[0048](adr/0048-migracoes-e-sementes.md).

```
modelo ──► checker/modelo.rs ──► record + MetaModelo (colunas, relações)
                │
                ├─► checker/consulta.rs: Gasto.onde(...).todos() é Type::Consulta;
                │   a DSL de colunas vira a árvore do titan-db
                ├─► checker/registro.rs: criar, buscar, salvar, excluir, ligar
                ├─► efeitos.rs: `le`/`escreve` pelo grafo; get que escreve é erro
                │
                ├─► codegen/banco.rs ──► impl titan_db::Modelo, static Tabela,
                │                        titan_db::todos::<M>(consulta).await?
                ├─► codegen/servidor.rs: transação por requisição, iniciar_com
                │   (abre o banco, confere as migrações), `migracao`, `semear`
                │
                └─► migracoes.rs ──► titan_esquema::Esquema ──► diferença ──► titan migracao criar
                                                 ▲
migracoes/*.toml ──► replay (titan-esquema) ─────┘──► TITAN_MIGRACOES no binário
                                                       │
                                     titan-db: aplicar_em/reverter_em, DDL do dialeto
```

- **`checker/modelo.rs`** desaçucara o `modelo` num `record` antes de tudo
  e guarda os metadados (`MetaModelo`). É deles que saem o código do banco
  e o esquema das migrações.
- **`checker/consulta.rs`** tipa a consulta (passos e fins) e a DSL de
  colunas. **`checker/registro.rs`** tipa o Active Record. Os dois dão à
  função os efeitos `le`/`escreve`, que **`efeitos.rs`** propaga como
  `assincrono` e `falivel`.
- **`codegen/banco.rs`** escreve o `impl titan_db::Modelo` de cada modelo e
  a consulta como a árvore do `titan-db`. **`codegen/servidor.rs`** põe quem
  escreve em `titan_db::transacao` dentro do `com_estado`. O `main` abre o
  banco, confere as migrações e ganha `migracao` e `semear`.
- **`migracoes.rs`** converte os metadados num `titan_esquema::Esquema` (a
  tabela de ligação uma vez só, os `padrao` como `preencher`) e lê
  `migracoes/`. O driver embute o texto delas, conferido pelo replay, em
  `TITAN_MIGRACOES`.
- **`titan-esquema`** (sem conexão): o esquema, as operações e as inversas,
  o replay, a diferença em fases, o TOML e o DDL de cada banco (com a
  recriação de tabela do SQLite). Usado pelo `titanc`, pela CLI e pelo
  `titan-db`.
- **`titan-db`:**
  - o `Banco` sobre sqlx, com um pool por dialeto atrás de features;
  - a árvore de consulta com todo valor como parâmetro;
  - as funções de execução e o Active Record;
  - a transação em `task_local` e a aplicação das migrações (transação por
    migração no Postgres e no SQLite, compensação no MySQL).
- **`titan-cli`:** `titan migracao criar|sql|estado`, e o aviso de
  `construir`/`servir` quando os modelos mudaram sem migração.
- **Testes de banco:** o SQLite roda sempre. O Postgres e o MySQL rodam com
  `TITAN_TESTE_POSTGRES`/`TITAN_TESTE_MYSQL`, e `scripts/testes-bancos.sh`
  sobe os dois no 192.168.18.10 só para a suíte.

## Formulários, sessão e segurança (Fase 7, Fatia 5)

ADRs [0049](adr/0049-sessao-em-cookie-cifrado-e-csrf.md) a
[0051](adr/0051-paginas-de-erro-e-a-linha-de-base-de-seguranca.md), e
[`seguranca.md`](seguranca.md) com o ASVS nível 1.

```
<form acao={rota(...)}> ──► visao.rs: titan_formulario("abre"|"campo"|"erro"...)
                                 │
                                 ├─► checker/formulario.rs: o record do corpo, os campos, os
                                 │   atributos do tipo e das regras (FormularioResolvido)
                                 ├─► driver.rs: confere_formularios (a rota existe, o record),
                                 │   confere_d1 (alteração só por página do servidor)
                                 └─► codegen: titan_web::formulario::abre/campo/erro...

requisição ──► sobrepoe_metodo (_metodo) ──► roteador ──► registra ──► cabeçalhos
                 ──► compressão ──► erros::camada ──► limite do corpo ──► envio_do_runtime
                 ──► confere_origem ──► sessao::camada ──► handler gerado
                                                              │
                     confere_csrf ◄─ prepara_reexibicao ◄─────┘
                     invalido(): 303 + flash (PRG) ou 422 JSON (API, X-Titan-Form)
```

- **`titan-web`:**
  - `sessao.rs`: o cookie cifrado (XChaCha20-Poly1305), o flash, o CSRF
    mascarado, o `__Host-` fora do loopback e o `no-store` na resposta que
    usou a sessão;
  - `formulario.rs`: o HTML das partes do `<form acao>`;
  - `servidor.rs`: a origem (`confere_origem`), o envio do runtime (o 303
    que vira 204 com `X-Titan-Destino`), as camadas e a ordem delas;
  - `erros.rs`: a página de erro para quem pede HTML, o JSON das `rotas
    api` (pelo `MatchedPath` e pelos prefixos) como anexo, e a página do
    programa (`erro -> f`) protegida contra pânico.
- **`titanc`:**
  - `checker/formulario.rs` resolve o formulário contra o record e as
    regras;
  - `driver.rs` confere a D1 com a fatia do cliente, e só põe o
    `formulario.js` na página que tem um `data-titan-form`;
  - `visao.rs` liga o evento ao valor do campo (`f(valor: string)`,
    `f(marcada: boolean)`);
  - `checker/rotas.rs` checa o `erro -> f` (a assinatura e os efeitos), e
    `codegen/servidor.rs` gera `pagina_de_erro_titan` e o `app_com_erros`
    com as rotas e os prefixos da API.
- **`titan-cliente`:** `formulario.js` decodifica o envio com o esquema do
  record (o mesmo do servidor, conferido pelo oráculo do t164), mostra os
  erros nos `{@erro}` e envia por `fetch` com `X-Titan-Form: 1`.
- **Testes:**
  - a integração `t160` a `t167`, com `t167_suite_de_seguranca` como a
    suíte de segurança;
  - o Playwright no 192.168.18.10: a loja com e sem JavaScript, o
    formulário e a página de erro.

## Contas, arquivos, tarefas e admin (Fase 7, Fatia 6)

ADRs [0052](adr/0052-senha-token-limite-e-o-login-na-sessao.md) a
[0060](adr/0060-login-por-oidc.md).

```
requisição ──► ... ──► sessao::camada (sessão, idioma) ──► handler gerado
                                                              │
   confere_csrf ──► usuario -> f (se a rota recebe U) ──► middlewares ──► controlador
                                                              │
                         titan_db::transacao { estado { controlador } }
                                                              │
      deu certo: confirma ──► ao_fim: arquivos, cache ──► acorda um trabalhador
      falhou:    desfaz   ──► ao_fim: apaga o que guardou, esquece o que ia guardar

./app (ou ./app trabalhar) ──► titan-tarefas: trabalhadores e agendador
                                  │  toma_em: empurra o prazo, soma a tentativa
                                  └─ a tarefa e a saída dela da fila: uma transação
```

- **As crates novas:**
  - `titan-contas`: as capabilities `senha`, `token` e `limite`;
  - `titan-arquivos`: `arquivos`, em disco ou S3;
  - `titan-email`: `email`, por SMTP;
  - `titan-tarefas`: os trabalhadores e o agendador. A fila em si, o SQL dela,
    está em `titan_db::fila`;
  - `titan-oidc`: `oidc`;
  - `titan-rede`: o TLS e o HTTP de saída das três que falam com outros. Não é
    capability.
- **`titan-web`:**
  - `sessao.rs`: o login (usuário, versão, hora) no cookie;
  - `ip.rs`: o endereço de quem pede, com os proxies de confiança;
  - `arquivo.rs`: o `multipart/form-data` e o tipo pelos bytes;
  - `ao_fim.rs`: o que espera a sorte da requisição (arquivos e cache);
  - `cache.rs`, `url.rs` (o `TITAN_URL`) e `idioma.rs`.
- **`titanc`:**
  - `checker/rotas.rs`: `usuario -> f` e o parâmetro do tipo dele
    (`Origem::Usuario`), e a rota de entrar. `checker/tarefas.rs`: o bloco
    `tarefas` e cada `tarefa(...)`;
  - `admin.rs`: troca `admin "/x" -> f` por um grupo de rotas e pelo módulo
    `titan_admin`, em texto Titan, antes do checker;
  - `traducoes.rs` e `checker/traducao.rs`: os arquivos de tradução e cada
    `t(...)`;
  - `capabilities.rs`: os records das capabilities (`email.Mensagem`,
    `oidc.Identidade`).
- **`titan-cli`:** `titan gerar autenticacao`, com os modelos em
  `modelos/autenticacao/`.
- **`titan-cliente`:** `arquivo.js` (o tipo pelos bytes, antes de enviar),
  `formata.js`, e o idioma no `nucleo.js`.
- **Testes:**
  - a integração `t170` a `t186`;
  - `gerar_autenticacao.rs`: o módulo de contas num projeto novo, por HTTP;
  - `titan-db/tests/fila.rs`: a fila nos três bancos, também sob carga;
  - os servidores de mentira de S3, SMTP e OIDC, em Rust, dentro dos testes;
  - o Playwright da loja: contas, admin e foto.

## Testes, geradores, editor e produção (Fase 7, Fatia 7)

ADRs [0061](adr/0061-testes-do-programa-em-titan.md) a
[0065](adr/0065-versoes-presas-e-integridade.md).

```
titan testar ──► driver::compile_testes: o programa + testes/*.titan (prefixo testes_)
                    │  build/<nome>-testes, com o programa sem otimizar
                    ▼
     corredor (titan-teste) ──► um processo por teste: cópia do SQLite migrado,
                                 pasta própria, app() pedido dentro do processo

titan gerar x ──► driver::inventario ──► Obra (arquivos, módulos, rotas, migração)
                                          └─ confere o programa; não compila: desfaz

editor ──► titan-lsp/projeto.rs ──► titanc::editor::do_projeto (aberto > disco)
                                     └─ problemas, tipos, usos e alvos por arquivo

SIGTERM ──► /_titan/pronto cai ──► TITAN_ESPERA_AO_PARAR ──► para de aceitar ──► termina
```

- **`titan-teste`:** a capability `teste` e o corredor. Não depende do servidor
  nem do banco: o `main` gerado diz como chamá-los.
- **`titan-cli`, `gerar/`:** `obra.rs` escreve e desfaz; `recurso.rs`,
  `pagina.rs` e `implantacao.rs` dizem o quê. O que o projeto declara vem de
  `driver::inventario`; o que ele pede do servidor, de `driver::necessidades`.
- **`titanc/src/editor.rs`:** a análise que não para no primeiro erro. As
  conferências são as do driver, e não uma cópia.
- **`titan-web/src/prontidao.rs`:** as duas rotas, por fora do roteador do
  programa, e a ordem de parar.
- **`titan-db/src/migracao.rs`:** `TITAN_MIGRAR`, e o DDL das tabelas do
  framework debaixo da mesma trava das migrações.
- **`titanc/src/dist.rs`:** o `integrity` dos arquivos do cliente.
- **Testes:** os da CLI (`testar.rs`, `gerar_recurso.rs`), os do LSP, a extensão
  (`npm test`), a integração `t188` a `t195`, e no servidor de homologação o
  Playwright, `e2e/implantacao/` e `e2e/comparacao/`.

## Quatro armadilhas do Cargo (por que `driver.rs` faz o que faz)

1. O `Cargo.toml` gerado em `build/<nome>/` leva um `[workspace]` **vazio**.
   Sem isso, o `cargo` tenta anexar esse diretório ao workspace pai
   (`titan-rust/Cargo.toml`) e a build quebra.
2. `titan-runtime` é referenciado por **caminho absoluto** no `Cargo.toml`
   gerado — sem rede, sem registry. O projeto gerado em `build/<nome>/` não é
   parte do workspace do compilador, então um caminho relativo dependeria de
   onde `--out` aponta.
3. O cargo decide pelo horário se um fonte mudou. Se o relógio volta (no WSL e
   nas máquinas virtuais ele se acerta sozinho), o build de antes parece mais
   novo que o `main.rs` recém-escrito, e o cargo entregaria o binário antigo,
   que no `TITAN_TARGET_DIR` pode ser o de outro programa.
   `depois_do_ultimo_build` põe o fonte depois da hora do binário e da do começo
   do build (`invoked.timestamp`), que é com a qual o cargo compara.
4. O projeto gerado recebe o `Cargo.lock` do workspace (T195). Sem ele, cada
   máquina resolveria as versões do dia. Como o cargo o enxuga no primeiro
   build, uma marca (`.versoes`) diz quando copiá-lo de novo: uma dependência
   que entrasse depois viria na versão mais nova, e não na conferida.
