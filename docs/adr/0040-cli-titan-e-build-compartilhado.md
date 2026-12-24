# ADR 0040 — CLI `titan` e o build do Cargo compartilhado

## Status

Aceito (Fase 7, Fatia 2, T132–T133).

## Contexto

O `titanc` compila um programa; um framework web precisa do ciclo do
`artisan`, do `manage.py` e do `fastapi dev`: criar o projeto, ver as rotas,
servir com recarga. Além disso, cada programa com `rotas` gera um crate que
depende do axum, do tokio e do serde. Compilados por projeto, em
`build/<nome>/target`, eles custam o build frio inteiro em cada projeto novo
e ocupam ~130 MB cada.

## Decisão

- **Crate `titan-cli`, binário `titan`**, sobre o `titanc` como biblioteca
  (ADR 0018):
  - `titan novo <nome>`: o esqueleto (`titan.toml`, um módulo de rotas, um
    controlador com record validado e estado, `.gitignore`);
  - `titan construir [dir]`: build de release; o binário fica na pasta do
    projeto;
  - `titan rotas [dir]`: a tabela, **só checando**, sem gerar nem compilar
    Rust;
  - `titan servir [dir]`: compila, sobe e recompila ao salvar um `.titan`
    ou o `titan.toml`. A troca só acontece se a versão nova compila: com
    erro, o servidor anterior segue no ar e o erro aparece no terminal. A
    observação é por consulta (300 ms), sem dependência de observador do
    sistema de arquivos.
- **`TITAN_TARGET_DIR`:** o driver o passa ao `cargo` como
  `CARGO_TARGET_DIR`. A CLI o define, se não vier do ambiente, como
  `~/.cache/titan/alvo` (ou `$XDG_CACHE_HOME/titan/alvo`). O `titanc`
  sozinho continua com o `build/<nome>/target` de sempre.
- **O binário final é trocado por `rename`**, não reescrito: o antigo pode
  estar rodando (`titan servir`), e escrever nele daria "Text file busy".

## Tempos medidos

Máquina de desenvolvimento (WSL2, 12 núcleos), release, exemplo
`examples/web/tarefas` (4 módulos, 9 rotas):

| build | tempo |
|---|---|
| frio (`TITAN_TARGET_DIR` vazio) | 16,1 s |
| incremental (mudança num controlador) | 1,5 s |
| outro projeto, com o diretório compartilhado já quente | 1,1 s |
| esqueleto do `titan novo`, incremental | 0,8 s |

O diretório compartilhado ocupa ~130 MB, uma vez só.

## Consequências

- O segundo projeto não recompila as dependências: o build frio só é pago
  uma vez por máquina (e de novo quando a versão das dependências muda).
- Dois `titan construir` simultâneos esperam o lock do Cargo; não há
  corrupção.
- `titan servir` interrompido com Ctrl+C leva junto o servidor (o terminal
  manda o sinal ao grupo); morto só com `kill <pid>`, o servidor filho
  fica órfão. Tratar sinais na CLI fica para quando ela tiver dependência
  de sinal.
