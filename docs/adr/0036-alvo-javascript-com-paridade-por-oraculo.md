# ADR 0036 — Segundo alvo: JavaScript em módulos ES, com a paridade conferida por oráculo

## Status

Aceito (Fase 7, Fatia 1, T120–T125).

## Contexto

O Titan Web (`../plano-web.md`) renderiza cada rota no servidor ou no
navegador, conforme a segurança dela: uma tela informativa pode ser SPA, e um
formulário interativo fica no servidor. Por isso o mesmo código Titan tem de
rodar nos dois lados (records, regras de validação, `json`, a lógica da
tela) e dar o mesmo resultado, senão a validação do cliente diria uma coisa
e a do servidor outra.

O pedido foi um frontend em ECMAScript, HTML5 e CSS3 modernos. Compilar o
Rust gerado para WebAssembly daria a mesma semântica de graça, mas traria um
binário e um runtime para baixar, uma ponte para o DOM e uma toolchain a mais.
Módulos ES legíveis, sem dependência, cabem no navegador e no Node do jeito
que são gerados.

## Decisão

- **Um backend novo, `titanc/src/js/`, sobre o mesmo `TypedProgram`.** O
  checker é um só: o alvo não muda o que é programa válido, com duas exceções.
  As capabilities variam por alvo (ver abaixo), e um literal integer fora de
  ±(2^53 − 1) é erro de compilação no alvo JS.
- **Saída:**
  - um módulo ES por módulo Titan em `build/<nome>/cliente/src/`;
  - o runtime (`crates/titan-cliente/js/`) gravado ao lado, em `src/titan/`,
    sem `npm` e sem dependência;
  - um `package.json` com `"type": "module"`.
- **CLI:**
  - `titanc --alvo rust|js|ambos` (o padrão é `rust`);
  - `--node` gera para o Node, que é a plataforma dos testes;
  - `--emit-js` só imprime os módulos.
- **Representação:**
  - integer é `Number` conferido em ±(2^53 − 1), e float é `Number`;
  - string é a do JS, mas `#`, `texto.*` e a ordem `<` seguem os bytes UTF-8
    e os code points, como no Rust;
  - array é `Array`, map é `Map`, e `T?` é `null`;
  - record é uma classe, com os métodos `static`; enum é uma classe com
    `variante` e `campos`;
  - `value` guarda o tipo, porque integer e float são o mesmo `Number`.
- **Semântica de valor:** a cópia entra onde o Rust clona (`precisa_clone`),
  e o argumento passa a referência, que faz o papel do `&mut` (ADR 0007).
- **Efeitos (ADR 0033):** `assincrono` vira `async`/`await`. `falivel` vira
  uma exceção `ErroTitan`, que o `executar` transforma em stderr e código 1,
  como o `encerrar` do Rust.
- **Nomes:** as funções saem como `titan_<nome>`, e os imports do runtime e
  dos módulos usam `$`, que o Titan não aceita em identificador. O código
  gerado não cita nenhuma global do JS.
- **Capabilities por alvo:**
  - `texto`, `json` e `tempo` existem nos dois alvos;
  - `io` só existe no Node, porque o navegador não tem sistema de arquivos,
    e o `io.js` nem entra no build do navegador;
  - `data` (Polars) só existe no Rust: no cliente, os dados vêm do servidor.
  - A recusa acontece na compilação, com o prefixo "alvo JS:".
- **A paridade é o contrato.** Para o mesmo programa e a mesma entrada, o
  binário Rust e o `node` dão o mesmo stdout, o mesmo stderr e o mesmo código
  de saída. Isso vale até para as mensagens de erro do runtime e as do
  `json.decodifica`, com linha, coluna e caminho. Quem confere:
  - os e2e de `hello`, `nucleo`, `compostos` e `lexer`, compilados com
    `--alvo ambos --node`;
  - o selfhost inteiro rodando no `node`;
  - um programa de borda;
  - os oráculos de `crates/titan-cliente/oraculo/`: o JSON, o dos mutantes
    do selfhost e, na T120, a formatação de float em 202 mil doubles.
- **`json.js` é um porte, não uma reimplementação.** Ele reproduz o leitor do
  `serde_json` 1.0.157 (inclusive o float sem `float_roundtrip`, que não é o
  do `Number()`), o `Deserialize` que o `serde_derive` gera, o
  `serde_path_to_error` e as traduções do `titan-json`. O `titan-json` fixa
  `serde_json =1.0.157` e `serde_path_to_error =0.1.20`, porque o projeto
  gerado resolve as dependências por conta própria, e a 1.0.157 já mudou o
  texto dos floats (`1e16` passou a sair `1e+16`).

## Divergências que ficam

1. **Integer fora de ±(2^53 − 1).** No Rust o `i64` vai até ±(2^63 − 1) (e o
   deslocamento lógico de um negativo passa de 2^53). O `Number` não guarda
   esses valores exatos, então o JS para o programa com
   `integer fora da faixa: o resultado passa de ±9007199254740991, o maior
   inteiro exato no JavaScript.`, em vez de dar outro resultado. As formas
   desse caso:
   - um literal fora da faixa é erro de compilação;
   - no `json.decodifica` é um erro com o caminho do campo, e só sai se o
     resto do texto estiver certo, para que um erro adiante continue igual
     ao do Rust;
   - `texto.para_inteiro` e `tempo.duracao_ms` dão a mensagem do núcleo.
2. **Tabelas Unicode.** O Rust usa as tabelas da versão dele, e o JS usa as
   da ICU do Node ou do navegador. Isso só aparece em code points atribuídos
   numa versão do Unicode e não na outra, em dois lugares: o `\p{White_Space}`
   das pontas (`texto.para_inteiro`, `tempo.duracao_ms`) e os escapes
   `\u{..}` do `Debug` de string nas mensagens do `json.decodifica`
   (`Grapheme_Extend` e não imprimíveis).
3. **A saída no navegador.** O `print` vai para o `console.log`, linha a
   linha, e não há código de saída. No Node a saída é bufferizada e o
   `executar` termina com `process.exitCode`, não com `process.exit()`: o
   `exit` descartaria o que ainda está na fila de um pipe cheio (bug achado
   na T124).
4. **Desempenho.** Não muda o resultado, mas o runtime JS tem de manter as
   complexidades do Rust. O `len()` do Rust é O(1), e o `#s` do JS conta
   bytes. O lexer do selfhost pergunta o tamanho do fonte a cada caractere,
   e por isso o `titanself` levava 11,5 s de CPU no `node` contra 0,49 s do
   binário. Com um cache de uma entrada no `string_len`, passou a levar
   0,44 s (T124).

## Consequências

- Uma mudança no runtime Rust, no runtime JS ou num dos codegens pede a
  contraparte no outro alvo. Os e2e conferem os dois alvos, e os oráculos
  manuais (`crates/titan-cliente/oraculo/*/oraculo.py`) cobrem o que os
  testes não alcançam. Atualizar o `serde_json` pede rodar o oráculo JSON de
  novo.
- O oráculo achou bugs do lado Rust que nenhum teste pegava: o
  `(a / b).floor()` que o rustc recusava (T121) e o `%` inteiro que dava
  `panic` com divisor zero e em `i64::MIN % -1`, agora
  `titan_runtime::imod` (T124). Um segundo alvo serve também de teste do
  primeiro.
- Os testes do alvo JS precisam do `node` no PATH. Sem ele, avisam e passam,
  como os da GPU sem OpenCL.
- O navegador de verdade (Playwright) entra com os componentes (F3) e roda
  só no servidor de homologação. A Fatia 1 confere a semântica no Node, que
  usa o mesmo V8 do Chrome.
