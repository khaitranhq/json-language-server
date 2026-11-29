use std::collections::HashMap;
use std::sync::Mutex;
use tower_lsp_server::gen_lsp_types::*;
use tower_lsp_server::jsonrpc::Result;
use tower_lsp_server::{Client, LanguageServer, LspService, Server};

struct Backend {
    client: Client,
    documents: Mutex<HashMap<Uri, String>>,
}

fn syntax_diagnostics(text: &str) -> Vec<Diagnostic> {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(_) => Vec::new(),
        Err(error) => {
            let line = text
                .lines()
                .nth(error.line().saturating_sub(1))
                .unwrap_or("");
            let mut byte_column = error.column().saturating_sub(1).min(line.len());
            while !line.is_char_boundary(byte_column) {
                byte_column -= 1;
            }
            let token_start = line[..byte_column]
                .char_indices()
                .rev()
                .take_while(|(_, character)| character.is_alphanumeric())
                .last()
                .map(|(offset, _)| offset)
                .unwrap_or(byte_column);
            let token_end = line[token_start..]
                .char_indices()
                .find(|(_, character)| !character.is_alphanumeric())
                .map(|(offset, _)| token_start + offset)
                .unwrap_or(line.len());
            let start = line
                .char_indices()
                .take_while(|(offset, _)| *offset < token_start)
                .map(|(_, character)| character.len_utf16() as u32)
                .sum();
            let end = line
                .char_indices()
                .take_while(|(offset, _)| *offset < token_end)
                .map(|(_, character)| character.len_utf16() as u32)
                .sum();
            let line_number = error.line().saturating_sub(1) as u32;
            vec![Diagnostic::new(
                Range::new(
                    Position::new(line_number, start),
                    Position::new(line_number, end),
                ),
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
    }
}

fn byte_offset(text: &str, position: Position) -> Option<usize> {
    let mut line_start = 0;
    for _ in 0..position.line {
        line_start += text[line_start..].find('\n')? + 1;
    }
    let line = text[line_start..].split('\n').next()?;
    let mut utf16_column = 0;
    for (offset, character) in line.char_indices() {
        if utf16_column == position.character {
            return Some(line_start + offset);
        }
        utf16_column += character.len_utf16() as u32;
    }
    (utf16_column == position.character).then_some(line_start + line.len())
}

impl LanguageServer for Backend {
    async fn initialize(&self, _: InitializeParams) -> Result<InitializeResult> {
        let mut result = InitializeResult::default();
        result.capabilities.text_document_sync =
            Some(TextDocumentSync::Options(TextDocumentSyncOptions::new(
                Some(true),
                Some(TextDocumentSyncKind::Incremental),
                None,
                None,
                Some(Save::Bool(true)),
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
        let diagnostics = syntax_diagnostics(&document.text);
        self.documents
            .lock()
            .unwrap()
            .insert(document.uri.clone(), document.text);
        self.client
            .publish_diagnostics(document.uri, diagnostics, Some(document.version))
            .await;
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        let uri = params.text_document.text_document_identifier.uri;
        let diagnostics = {
            let mut documents = self.documents.lock().unwrap();
            let Some(text) = documents.get_mut(&uri) else {
                return;
            };
            for change in params.content_changes {
                match change {
                    TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(
                        change,
                    ) => *text = change.text,
                    TextDocumentContentChangeEvent::TextDocumentContentChangePartial(change) => {
                        if let (Some(start), Some(end)) = (
                            byte_offset(text, change.range.start),
                            byte_offset(text, change.range.end),
                        ) && start <= end
                        {
                            text.replace_range(start..end, &change.text);
                        }
                    }
                }
            }
            syntax_diagnostics(text)
        };
        self.client
            .publish_diagnostics(uri, diagnostics, Some(params.text_document.version))
            .await;
    }

    async fn did_save(&self, params: DidSaveTextDocumentParams) {
        let uri = params.text_document.uri;
        let diagnostics = {
            let mut documents = self.documents.lock().unwrap();
            let Some(text) = documents.get_mut(&uri) else {
                return;
            };
            if let Some(saved_text) = params.text {
                *text = saved_text;
            }
            syntax_diagnostics(text)
        };
        self.client
            .publish_diagnostics(uri, diagnostics, None)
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
