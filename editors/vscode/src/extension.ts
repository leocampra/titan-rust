// Cliente VS Code para o titan-lsp (PRD.md, T51 e T191).
//
// Sobe o binário `titan-lsp` (crates/titan-lsp) via stdio. As posições vão em
// UTF-16, o padrão do protocolo e o que o VS Code usa por dentro.

import * as vscode from "vscode";
import {
  LanguageClient,
  LanguageClientOptions,
  ServerOptions,
} from "vscode-languageclient/node";

let client: LanguageClient | undefined;

export function activate(context: vscode.ExtensionContext): void {
  const config = vscode.workspace.getConfiguration("titan");
  const command = config.get<string>("serverPath", "titan-lsp");

  const serverOptions: ServerOptions = {
    command,
    args: [],
  };

  // Um programa do Titan Web é mais que os `.titan`: o servidor confere os
  // templates, o manifesto e as traduções junto. Num `.html` que não é de
  // programa nenhum, ele não responde nada.
  const clientOptions: LanguageClientOptions = {
    documentSelector: [
      { scheme: "file", language: "titan" },
      { scheme: "file", language: "html" },
      { scheme: "file", pattern: "**/titan.toml" },
      { scheme: "file", pattern: "**/traducoes/*.toml" },
    ],
    // O que muda fora do editor: o git, um gerador da CLI.
    synchronize: {
      fileEvents: [
        vscode.workspace.createFileSystemWatcher("**/*.{titan,html,css}"),
        vscode.workspace.createFileSystemWatcher("**/titan.toml"),
        vscode.workspace.createFileSystemWatcher("**/traducoes/*.toml"),
      ],
    },
  };

  client = new LanguageClient(
    "titanLanguageServer",
    "Titan Language Server",
    serverOptions,
    clientOptions,
  );

  context.subscriptions.push(client);
  client.start();
}

export function deactivate(): Thenable<void> | undefined {
  return client?.stop();
}
