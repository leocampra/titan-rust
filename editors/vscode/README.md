# Titan para VS Code

O que a extensão dá ao editor (PRD.md, T51; o Titan Web entrou na T191 e na
T192):

- **realce** dos `.titan` (`syntaxes/titan.tmLanguage.json`) e do que um
  template põe no HTML: `{exp}`, `{#se}`, `{#para}`, `{@erro campo}`
  (`syntaxes/visao.tmLanguage.json`, injetada na gramática do HTML);
- **o servidor** `titan-lsp` (`crates/titan-lsp`), por stdio, com os erros, o
  hover, o ir para a definição e o completar.

O servidor analisa o **programa inteiro**, a partir do `titan.toml` mais
próximo. Um campo que muda de nome num `modelo` aparece como erro no template
que o usa, mesmo com o template fechado. Um `.titan` fora de um projeto é
analisado sozinho.

| Onde | O que completa |
|---|---|
| `catalogo.` | as funções e os tipos do módulo |
| `produto.`, `f(x).`, `lista[1].` | os campos e os métodos do record |
| `Produto.`, `Produto.onde(...).` | os passos e os fins da consulta |
| `Produto.onde(`, `.com(` | as colunas e as relações do modelo |
| `nome: ` | os tipos |
| `rota("`, `t("`, `tarefa("` | as rotas, as mensagens e as tarefas |
| `{` num template | as props, o estado e as funções do componente |
| `<`, `<ui.` | os componentes |
| `<ui.Cartao ` | as props que ainda faltam |
| `{#`, `{:`, `{/`, `{@` | os blocos |
| `{@erro `, `name="` num `<form acao>` | os campos do formulário |

O hover e o ir para a definição valem também em `rota("detalhe")` (vai para o
controlador), `t("chave")` (para o arquivo da mensagem), `<ui.Cartao>` (para o
componente), `visao "cartao.html"` e `import catalogo` (para o arquivo).

A extensão não está publicada no marketplace.

## Compilar o `titan-lsp`

Da raiz do workspace Rust (`titan-rust/`):

```bash
cargo build --release -p titan-lsp
```

O binário fica em `target/release/titan-lsp`. A extensão o procura no `PATH`.
Ponha `target/release/` no `PATH`, rode `cargo install --path
crates/titan-lsp`, ou escreva o caminho absoluto em `titan.serverPath`
(Settings → Extensions → Titan → Server Path).

## Rodar em desenvolvimento (F5)

1. Instale as dependências e compile o cliente:

   ```bash
   cd editors/vscode
   npm install
   npm run compile
   npm test          # o realce, com o motor de gramáticas do VS Code
   ```

2. Abra a pasta `editors/vscode/` no VS Code e aperte **F5**: abre outra
   janela com a extensão carregada.
3. Nela, abra `examples/web/loja/`, um projeto com módulos e templates, ou
   `examples/nucleo.titan`, um arquivo sozinho.

## Limites

- O realce dos templates vale em todo `.html` aberto, porque uma gramática do
  VS Code não sabe de que projeto o arquivo é. `{{ x }}`, de outros
  frameworks, fica como está.
- O servidor refaz a análise do programa a cada mudança. Na loja de exemplo
  são 34 ms.

## Estrutura

```
editors/vscode/
├── package.json                       # manifesto da extensão
├── language-configuration.json        # comentários, pares, indentação
├── syntaxes/titan.tmLanguage.json     # a gramática dos .titan
├── syntaxes/visao.tmLanguage.json     # a dos templates, injetada no HTML
├── src/extension.ts                   # o cliente do titan-lsp
├── test/realce.test.js                # os testes das gramáticas
└── .vscode/{launch,tasks}.json        # suporte a F5
```
