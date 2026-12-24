# ADR 0045 — `decimal`, `data` e `data_hora` como tipos da linguagem

## Status

Aceito (Fase 7, Fatia 4, T146–T147).

## Contexto

Um sistema com banco guarda dinheiro e datas. O `float` erra centavos, e um
texto livre não compara nem conta datas. Os dois alvos precisam dar o mesmo
resultado: o servidor em Rust e o navegador em JS, sem o `Date` do JS (que
depende do fuso da máquina) e sem o `Number` como dinheiro.

## Decisão

- **`decimal`** é um nome de tipo da linguagem.
  - O literal num lugar de decimal é lido do texto como foi escrito
    (`32.90` guarda as duas casas). Expoente, mais de 28 casas ou mais de
    38 dígitos é erro de compilação.
  - `+`, `-`, `*` e a comparação são exatos. `/`, `%`, `//`, `^` e a
    mistura com `float` são erro, com a saída: `decimal.divide(a, b,
    casas)` (meio para o par). As conversões são explícitas (`as decimal`,
    `as float`).
  - No Rust, `titan_runtime::Decimal` (mantissa `i128` e escala); no JS,
    `decimal.js` sobre `BigInt`. No JSON é sempre texto (`"32.90"`), e o
    número é recusado na volta.
- **`data` e `data_hora`**, com o mesmo calendário nos dois alvos, conta
  por conta:
  - `data` são os dias desde 1970-01-01, e `data_hora` os milissegundos
    desde a época em UTC (o microssegundo não chega a 9999 no `Number`);
  - o literal é uma string conferida na compilação (`"2026-12-11"`, RFC
    3339 com fuso), e só se compara com o mesmo tipo; as contas são da
    capability `tempo`;
  - o fuso vem de nome IANA: `jiff` no Rust (com o tzdb embutido de
    reserva) e `Intl` no JS. Um deslocamento como `+03:00` é recusado nos
    dois, porque só um deles o aceitaria.
- **O efeito `relogio`** (`tempo.agora`, `tempo.hoje`) é inferido como os
  outros. Ele não muda o código gerado: existe para recusar o relógio no
  componente, cujo HTML tem de ser o mesmo no servidor e no navegador.
- **Paridade por oráculo**, como no ADR 0036: 3000 casos de decimal e 2000
  de datas e fusos dão as mesmas linhas no Rust e no Node.

## Consequências

- Dinheiro e datas passam pelo JSON, pelas props das telas, pela query e
  pelo OpenAPI (`format: decimal`, `date`, `date-time`) sem perder casas
  nem mudar de dia.
- A tela que não usa decimal ou datas não baixa o `decimal.js` nem o
  `datas.js`: o descritor de tipo leva o leitor.
- O banco (ADR 0046) guarda cada um no tipo exato de cada dialeto.
- Somar dias ou dividir dinheiro pede uma função com nome. É mais longo que
  um operador, mas a escolha de arredondamento fica explícita.
