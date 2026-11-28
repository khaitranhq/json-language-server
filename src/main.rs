use std::collections::HashMap;
use std::sync::Mutex;
use tower_lsp_server::gen_lsp_types::*;
use tower_lsp_server::jsonrpc::Result;
use tower_lsp_server::{Client, LanguageServer, LspService, Server};

struct Backend {
    client: Client,
    documents: Mutex<HashMap<Uri, String>>,
}

impl LanguageServer for Backend {
    async fn initialize(&self, _: InitializeParams) -> Result<InitializeResult> {
        let mut result = InitializeResult::default();
        result.capabilities.text_document_sync =
            Some(TextDocumentSync::Options(TextDocumentSyncOptions::new(
                Some(true),
                Some(TextDocumentSyncKind::None),
                None,
                None,
                None,
            )));
        Ok(result)
    }

    async fn initialized(&self, _: InitializedParams) {
        self.client
            .log_message(MessageType::Info, "server initialized!")
            .await;
    }

    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        let document = params.text_document;
        let diagnostics = match serde_json::from_str::<serde_json::Value>(&document.text) {
            Ok(_) => Vec::new(),
            Err(error) => {
                let line = document
                    .text
                    .lines()
                    .nth(error.line().saturating_sub(1))
                    .unwrap_or("");
                let byte_column = error.column().saturating_sub(1);
                let character = line
                    .char_indices()
                    .take_while(|(offset, _)| *offset < byte_column)
                    .map(|(_, character)| character.len_utf16() as u32)
                    .sum();
                let position = Position::new(error.line().saturating_sub(1) as u32, character);
                vec![Diagnostic::new(
                    Range::new(position, position),
                    Some(DiagnosticSeverity::Error),
                    None,
                    None,
                    Some("json".into()),
                    error.to_string().into(),
                    None,
                    None,
                    None,
                )]
            }
        };
        self.documents
            .lock()
            .unwrap()
            .insert(document.uri.clone(), document.text);
        self.client
            .publish_diagnostics(document.uri, diagnostics, Some(document.version))
            .await;
    }
}

#[tokio::main]
async fn main() {
    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();

    let (service, socket) = LspService::new(|client| Backend {
        client,
        documents: Mutex::new(HashMap::new()),
    });
    Server::new(stdin, stdout, socket).serve(service).await;
}
