//! Language server do Titan (PRD.md, T48/T49/T50): abre um `.titan` e mostra
//! o erro sublinhado, o tipo sob o cursor, salta para a declaração e
//! completa símbolos, membros de módulo e métodos.
//!
//! Roda `lex → parse → check` sobre o buffer **em memória** a cada
//! `didOpen`/`didChange`; nunca invoca o `cargo` (PRD.md, decisão 6 da Fase
//! 4) — diferente de `driver::compile`, que gera Rust e builda de verdade.
//!
//! **Conversão de posição:** `ast::Loc` é 1-indexado e conta colunas em
//! caracteres Unicode (o lexer itera `.chars()`, não bytes); o LSP é
//! 0-indexado e usa UTF-16 por padrão. A spec permite anunciar
//! `positionEncoding: "utf-32"` em `initialize` para evitar essa conversão,
//! mas **o cliente real desta fase não aceita** — `vscode-languageclient`
//! só oferece `general.positionEncodings: ["utf-16"]` e derruba a conexão
//! (`throw new Error("Unsupported position encoding...")`,
//! `client.js:835`) se o servidor responder qualquer coisa diferente de
//! `"utf-16"` (ou omitir o campo). Por isso o servidor anuncia
//! `positionEncoding: "utf-16"` de verdade e converte char→UTF-16 em
//! `loc_to_position`/`position_to_loc` (`analysis.rs`), em vez de
//! `line - 1` / `col - 1` direto. Acentos do português (`ç`, `ã`, `é`...)
//! são todos do BMP — 1 char, 1 unidade UTF-16 — então não expõem o erro; um
//! caractere fora do BMP (ex. emoji, coberto em teste unitário) exigiria 2
//! unidades UTF-16 e a conversão direta erraria a posição a partir dali.
//!
//! **O programa inteiro (Titan Web, T191).** Um documento é de um programa: o
//! do `titan.toml` mais próximo, ou o arquivo sozinho. Cada mudança refaz a
//! análise do programa todo ([`titanc::editor`]), com os textos abertos por
//! cima dos do disco, e publica os problemas de **cada** arquivo no lugar
//! dele: um campo que muda de nome no `modelo` aparece no template que o usa.
//!
//! O hover, o ir para a definição (T49) e o completar (T50) usam a mesma
//! análise. O completar a refaz com um remendo no texto, porque no momento de
//! completar o arquivo quase nunca se lê (ver `completion.rs`).
//!
//! As análises rodam uma de cada vez, com o estado trancado: o `tower-lsp`
//! atende os pedidos na ordem em que chegam, então um hover logo depois de uma
//! mudança espera a análise dela. Se várias mudanças se acumulam, só a última
//! analisa.

mod analysis;
mod completion;
mod diagnostics;
mod position;
mod projeto;
mod texto;

use std::path::{Path, PathBuf};

use tokio::sync::Mutex;
use tower_lsp::jsonrpc::Result as RpcResult;
use tower_lsp::lsp_types::*;
use tower_lsp::{Client, LanguageServer, LspService, Server};

use position::{loc_to_position, position_to_loc};
use projeto::{Estado, caminho_de};

struct Backend {
    client: Client,
    estado: Mutex<Estado>,
}

impl Backend {
    fn new(client: Client) -> Self {
        Backend { client, estado: Mutex::default() }
    }

    /// Confere o programa do arquivo e publica os problemas, se nenhuma outra
    /// mudança chegou depois da de número `vez`.
    async fn publica(&self, caminho: &Path, vez: u64) {
        let mut estado = self.estado.lock().await;
        if estado.mudancas != vez {
            return;
        }
        for (uri, problemas) in estado.confere(caminho) {
            self.client.publish_diagnostics(uri, problemas, None).await;
        }
    }

    async fn muda(&self, uri: Url, texto: String) {
        let (caminho, vez) = {
            let mut estado = self.estado.lock().await;
            (estado.abre(uri, texto), estado.mudancas)
        };
        self.publica(&caminho, vez).await;
    }

    /// O nome sob o cursor, com o que se sabe dele.
    async fn sob_o_cursor(&self, onde: &TextDocumentPositionParams) -> Option<(analysis::Achado, Range, Option<Location>)> {
        let caminho = caminho_de(&onde.text_document.uri);
        let mut estado = self.estado.lock().await;
        let texto = estado.texto(&caminho)?;
        let analise = estado.analise(&caminho)?;
        let achado = analysis::sob_o_cursor(&analise, &caminho, &texto, position_to_loc(&texto, &onde.position))?;
        let trecho = |texto: &str, inicio: titanc::ast::Loc, tamanho: usize| {
            let fim = titanc::ast::Loc { line: inicio.line, col: inicio.col + tamanho };
            Range { start: loc_to_position(texto, &inicio), end: loc_to_position(texto, &fim) }
        };
        let destino = achado.onde.as_ref().and_then(|(arquivo, loc)| {
            let texto: PathBuf = arquivo.clone();
            let fonte = estado.texto(&texto).unwrap_or_default();
            Some(Location { uri: estado.uri(arquivo)?, range: trecho(&fonte, *loc, 0) })
        });
        let aqui = trecho(&texto, achado.inicio, achado.tamanho);
        Some((achado, aqui, destino))
    }
}

/// O que abre a lista sozinho: o ponto, as aspas de um nome, a tag e o bloco
/// de um template.
const GATILHOS: &[&str] = &[".", "\"", "<", "#", "@"];

#[tower_lsp::async_trait]
impl LanguageServer for Backend {
    async fn initialize(&self, _params: InitializeParams) -> RpcResult<InitializeResult> {
        Ok(InitializeResult {
            capabilities: ServerCapabilities {
                position_encoding: Some(PositionEncodingKind::UTF16),
                text_document_sync: Some(TextDocumentSyncCapability::Kind(
                    TextDocumentSyncKind::FULL,
                )),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                definition_provider: Some(OneOf::Left(true)),
                completion_provider: Some(CompletionOptions {
                    trigger_characters: Some(GATILHOS.iter().map(|g| g.to_string()).collect()),
                    ..CompletionOptions::default()
                }),
                ..ServerCapabilities::default()
            },
            server_info: Some(ServerInfo {
                name: "titan-lsp".to_string(),
                version: Some(env!("CARGO_PKG_VERSION").to_string()),
            }),
        })
    }

    async fn initialized(&self, _params: InitializedParams) {
        self.client
            .log_message(MessageType::INFO, "titan-lsp inicializado")
            .await;
    }

    async fn shutdown(&self) -> RpcResult<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        self.muda(params.text_document.uri, params.text_document.text).await;
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        // Sincronização FULL (anunciada em `initialize`): a última mudança
        // sempre carrega o texto completo do documento.
        if let Some(change) = params.content_changes.into_iter().next_back() {
            self.muda(params.text_document.uri, change.text).await;
        }
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        let (caminho, vez) = {
            let mut estado = self.estado.lock().await;
            (estado.fecha(&params.text_document.uri), estado.mudancas)
        };
        self.publica(&caminho, vez).await;
    }

    /// Um arquivo do projeto mudou fora do editor (o `git`, um gerador da
    /// CLI): todos os programas abertos são conferidos de novo.
    async fn did_change_watched_files(&self, _params: DidChangeWatchedFilesParams) {
        let (abertos, vez) = {
            let mut estado = self.estado.lock().await;
            estado.mudou_o_disco();
            (estado.um_por_programa(), estado.mudancas)
        };
        for caminho in abertos {
            self.publica(&caminho, vez).await;
        }
    }

    async fn hover(&self, params: HoverParams) -> RpcResult<Option<Hover>> {
        let achado = self.sob_o_cursor(&params.text_document_position_params).await;
        Ok(achado.map(|(achado, aqui, _)| Hover {
            contents: HoverContents::Markup(MarkupContent { kind: MarkupKind::Markdown, value: achado.texto }),
            range: Some(aqui),
        }))
    }

    async fn goto_definition(
        &self,
        params: GotoDefinitionParams,
    ) -> RpcResult<Option<GotoDefinitionResponse>> {
        let achado = self.sob_o_cursor(&params.text_document_position_params).await;
        Ok(achado.and_then(|(_, _, destino)| destino).map(GotoDefinitionResponse::Scalar))
    }

    async fn completion(&self, params: CompletionParams) -> RpcResult<Option<CompletionResponse>> {
        let caminho = caminho_de(&params.text_document_position.text_document.uri);
        let mut estado = self.estado.lock().await;
        let Some(texto) = estado.texto(&caminho) else {
            return Ok(None);
        };
        let cursor = position_to_loc(&texto, &params.text_document_position.position);
        Ok(Some(CompletionResponse::Array(completion::completa(&mut estado, &caminho, &texto, cursor))))
    }
}

#[tokio::main]
async fn main() {
    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();

    let (service, socket) = LspService::new(Backend::new);
    Server::new(stdin, stdout, socket).serve(service).await;
}
