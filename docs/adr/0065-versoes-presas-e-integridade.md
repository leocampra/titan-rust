# ADR 0065 — As versões das dependências e a integridade do que se serve

## Status

Aceito (Fase 7, Fatia 7, T195).

## Contexto

O programa gerado não tinha `Cargo.lock`: cada máquina compilava com as versões
mais novas do dia, que ninguém tinha testado nem conferido. A primeira auditoria
do `Cargo.lock` do próprio framework achou 28 falhas conhecidas, entre elas no
TLS e no SMTP.

## Decisão

- **O programa compila com o `Cargo.lock` do framework.** O `titanc` o copia
  para o projeto gerado, e o cargo tira dele o que o programa não usa. Ele volta
  inteiro quando as dependências, ou o do framework, mudam.
- **O fork do `hashbrown` fica com o Polars** (ADR 0027). O programa sem
  `import data` não tem o `[patch]`, e o cargo trocaria essa entrada pela versão
  mais nova do dia, como fez até a T198. O `titanc` a troca pela mesma versão, do
  crates.io, e um teste confere que nada entra fora do `Cargo.lock` do framework.
- **`scripts/auditoria.sh` o confere contra o RustSec.** Falha de segurança ou
  de memória é erro; projeto sem manutenção e versão retirada, aviso. É um
  arquivo só para conferir, e vale para todos os programas.
- **Toda página leva o `integrity`** do CSS e dos scripts que pede, e o
  importmap leva o dos módulos importados. O navegador não roda um arquivo que
  chegou trocado ou pela metade.
- **É SHA-256,** e não SHA-384: a soma vai em toda página, e a força basta.

## Consequências

- A correção de uma dependência só chega ao programa quando se atualiza o
  framework e se compila de novo.
- Restam 4 avisos de projeto sem manutenção, todos do lado do Polars, que só
  entra em programas com `import data`.
- O `integrity` do importmap só vale nos navegadores que o leem. Nos outros,
  fica o do atributo.
- A auditoria precisa de alguém que a rode: não há CI neste repositório.
