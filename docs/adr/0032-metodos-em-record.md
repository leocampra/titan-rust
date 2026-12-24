# ADR 0032 — Métodos em record: `function R:m()` com `self` e `function R.f()` associada

## Status

Aceito (Fase 7, T115).

## Contexto

O framework web (Titan Web, `plano-web.md`) se apoia em modelos com
comportamento: `Produto.novo(...)`, `p.repor(3)`, `pedido.validar()`, como no
Laravel, no Django e no Pydantic. Até a T114 só tipos **opacos** de
capability tinham métodos (`df.soma("valor")`, ADR 0014), e eles eram
resolvidos contra a tabela de `capabilities.rs`. Um record do usuário só
tinha campos; o comportamento ficava em funções soltas, que recebiam o record
como primeiro argumento.

## Decisão

- **Declaração**, no idioma do Lua que inspira o Titan:
  - `function R:m(params)` declara um **método**. O receptor é `self`, do tipo
    `R`;
  - `function R.f(params)` declara uma **função associada**, sem receptor
    (o construtor `Produto.novo(...)` é o caso típico).
- **Chamada:**
  - `p.m(args)` ou `p:m(args)`, que convergem no checker como na ADR 0014
    (`.` continua sendo a forma preferida);
  - `R.f(args)`;
  - entre módulos: `modelos.Produto.novo(...)`, e `p.repor(3)` sobre um
    `modelos.Produto`.
- **`self` é um parâmetro composto como outro qualquer** (ADR 0007): vai por
  `&mut`, então `self.saldo = self.saldo + n` alcança o valor de quem chamou.
- **Recusas**, todas com mensagem em português:
  - método em record de outro módulo, que deve ser declarado no módulo do
    record;
  - método em `enum` (nesta fase, só record);
  - método com o nome de um campo;
  - `self` como parâmetro explícito;
  - método duplicado;
  - `local function R:m()`.
- **Rust gerado:** um `impl R` logo depois da `struct`, com **funções
  associadas**. O receptor vira `self_titan: &mut R`, e não `&mut self`:

  ```rust
  impl Ponto {
      pub fn titan_novo(x: i64) -> Ponto { ... }
      pub fn titan_anda(self_titan: &mut Ponto, d: i64) { ... }
  }
  // p.anda(2)  →  Ponto::titan_anda(&mut p, 2);
  ```

  Dentro do corpo, o receptor é só mais um parâmetro composto, e todo o
  backend (empréstimos, lugares, o escape de `self` em `ident`) já lida com
  ele sem caso especial. Um record sem métodos não ganha `impl`, então o Rust
  dos programas antigos fica byte a byte igual.
- **Exports e LSP:** `ModuloExportado::metodos` leva os métodos para quem
  importa. O LSP mostra o hover e completa depois de `p.` (métodos) e de
  `Produto.` (funções associadas).

## Consequências

- A ADR 0014 vale para a **chamada**. A **declaração** com `:` segue o
  original, porque é nela que o `:` diz algo que o `.` não diz: que existe
  `self`.
- Um record ganha comportamento só no módulo que o declara. Assim, quem lê o
  módulo `modelos` vê tudo o que um `Produto` sabe fazer, sem procurar
  métodos espalhados pelo projeto.
- Um método pode ser gerado pelo compilador: desde a T118, o `validar()`
  (ADR 0035). O nome gerado ocupa o mesmo espaço dos nomes do usuário, e
  declarar um `validar` à mão nesse record é erro.
- Os métodos entram no grafo de efeitos (ADR 0033) como as funções: um
  método que chama algo assíncrono também fica assíncrono.
- Dois bugs antigos do codegen apareceram aqui e foram corrigidos:
  - um composto temporário como argumento (`f(mk())`) caía num
    `unreachable!`;
  - um parâmetro composto com nome de palavra do Rust (`type`) saía sem
    escape.
