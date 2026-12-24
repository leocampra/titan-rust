# ADR 0033 — Efeitos `assincrono` e `falivel` inferidos pelo grafo de chamadas

## Status

Aceito (Fase 7, T116).

## Contexto

O servidor do Titan Web roda sobre axum/tokio, e quase tudo o que um
controlador faz (banco, HTTP, arquivo, espera) é **assíncrono** no Rust e
**pode falhar**. No Rust isso aparece na assinatura: `async fn`, `.await`,
`Result<T, E>` e `?`. Pedir ao usuário do Titan que marque cada função com
essas "cores" seria ruído: uma função que passa a chamar o banco obrigaria a
reescrever a cadeia inteira de quem a chama. Quem sabe se uma operação é
assíncrona ou falível é a **capability** que a implementa.

## Decisão

- **Os efeitos não têm sintaxe.** O compilador os infere (`efeitos.rs`):
  - os efeitos de base vêm de `CapabilityFn::efeitos`. A primeira capability
    com efeitos é a `tempo`: `esperar(ms)` é assíncrona e falível, e
    `duracao_ms(texto)` é só falível;
  - o grafo de chamadas tem um vértice por função e por método do módulo;
  - os componentes fortemente conexos saem pelo algoritmo de Tarjan, e cada
    componente recebe a união dos efeitos de quem ele chama. Assim, a
    recursão direta e a mútua recebem os mesmos efeitos;
  - um componente com ciclo recebe um número, e o codegen põe `Box::pin` só
    nas chamadas assíncronas **dentro do mesmo ciclo**, porque um `async fn`
    recursivo no Rust precisa de indireção;
  - entre módulos, os efeitos vão pelos exports (`ModuloExportado::efeitos` e
    `Metodo::efeitos`).
- **Rust gerado:**
  - uma função assíncrona vira `async fn`, e cada chamada a ela recebe
    `.await`;
  - uma função falível devolve `Result<T, titan_runtime::Erro>` (ou
    `Result<(), ...>` quando não tem valor), cada chamada a ela recebe `?`,
    os `return` viram `return Ok(..)`, e uma função sem valor termina em
    `Ok(())`.
- **`main`:** o shim do `fn main()` chama
  `titan_runtime::executar(titan_main(...))` quando a `main` é assíncrona, e
  `titan_runtime::encerrar(...)` quando é falível. O `encerrar` escreve a
  mensagem em stderr e devolve o código de saída 1, como o `abortar` do
  runtime. O `executar` sobe um tokio `current_thread` e fica atrás da
  feature `assincrono` do `titan-runtime`, que o `driver` liga só quando a
  `main` é assíncrona.
- **Desvio do PRD:** o PRD falava em `#[tokio::main]`. O resultado é o mesmo,
  mas a macro faria todo programa assíncrono compilar `tokio-macros` e `syn`.
  A função do runtime não exige isso.

## Consequências

- A assinatura Rust de uma função depende do que ela chama. Trocar uma folha
  do grafo muda as assinaturas de toda a cadeia acima, mas só no código
  gerado: o fonte Titan não muda.
- Ainda não há como **tratar** um erro em Titan (não há `try`/`catch` nem
  `Result` visível). O erro sobe até o `main`, que imprime a mensagem e sai
  com código 1. O framework web vai parar a propagação na fronteira da
  rota, onde o erro vira resposta HTTP.
- O spike da T116 confirmou no Rust puro as quatro peças de que o desenho
  depende: um `&mut` atravessando `.await` (ADR 0007), `for` com `await` no
  corpo, `Box::pin` na chamada recursiva e o futuro sendo `Send`.
- Um programa sem nenhuma capability com efeito gera o Rust de antes, byte a
  byte. Os `examples/` e o `selfhost/` provam isso.
