use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use tower_lsp_server::gen_lsp_types::*;
use tower_lsp_server::jsonrpc::Result;
use tower_lsp_server::{Client, LanguageServer, LspService, Server};

struct Backend {
    client: Client,
    documents: Mutex<HashMap<Uri, String>>,
    schema: Mutex<Option<Value>>,
}

fn find_object_at_cursor(text: &str, offset: usize) -> Option<(Vec<String>, Vec<String>)> {
    let mut stack: Vec<(char, Vec<String>, Vec<String>)> = Vec::new();
    let mut string = String::new();
    let mut quoted = false;
    let mut escaped = false;
    let mut last_string = None;
    let mut expecting_key = true;
    for character in text[..offset].chars() {
        if quoted {
            if escaped {
                string.push(character);
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == '"' {
                quoted = false;
                last_string = Some(std::mem::take(&mut string));
            } else {
                string.push(character);
            }
            continue;
        }
        match character {
            '"' => {
                quoted = true;
                string.clear();
            }
            '{' | '[' => {
                let path = if let Some((_, parent, _)) = stack.last() {
                    let mut path = parent.clone();
                    if let Some(key) = last_string.take() {
                        path.push(key);
                    }
                    if stack.last().is_some_and(|(kind, _, _)| *kind == '[') {
                        path.push("[]".into());
                    }
                    path
                } else {
                    Vec::new()
                };
                stack.push((character, path, Vec::new()));
                expecting_key = true;
            }
            '}' | ']' => {
                stack.pop();
                last_string = None;
                expecting_key = false;
            }
            ':' if expecting_key => {
                if let (Some((_, _, keys)), Some(key)) = (stack.last_mut(), last_string.take()) {
                    keys.push(key.clone());
                    last_string = Some(key);
                }
                expecting_key = false;
            }
            ',' => {
                last_string = None;
                expecting_key = true;
            }
            _ => {}
        }
    }
    if quoted || !expecting_key && last_string.is_some() {
        return None;
    }
    stack
        .last()
        .filter(|(kind, _, _)| *kind == '{')
        .map(|(_, path, keys)| (path.clone(), keys.clone()))
}

fn validate_value(
    value: &Value,
    schema: &Value,
    text: &str,
    offset: usize,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let valid_type = match schema["type"].as_str() {
        Some("object") => value.is_object(),
        Some("array") => value.is_array(),
        Some("string") => value.is_string(),
        Some("integer") => value.as_i64().is_some() || value.as_u64().is_some(),
        Some("number") => value.is_number(),
        Some("boolean") => value.is_boolean(),
        Some("null") => value.is_null(),
        _ => true,
    };
    if !valid_type {
        diagnostics.push(schema_error(
            text,
            offset,
            value,
            format!("Expected {}", schema["type"].as_str().unwrap_or("value")),
        ));
        return;
    }
    if let Some(choices) = schema["enum"].as_array()
        && !choices.contains(value)
    {
        diagnostics.push(schema_error(
            text,
            offset,
            value,
            "Value is not in enum".into(),
        ));
    }
    if let (Some(number), Some(minimum)) = (value.as_f64(), schema["minimum"].as_f64())
        && number < minimum
    {
        diagnostics.push(schema_error(
            text,
            offset,
            value,
            format!("Value must be at least {minimum}"),
        ));
    }
    if let (Some(string), Some(minimum)) = (value.as_str(), schema["minLength"].as_u64())
        && (string.chars().count() as u64) < minimum
    {
        diagnostics.push(schema_error(
            text,
            offset,
            value,
            format!("String must have at least {minimum} characters"),
        ));
    }
    if let Some(object) = value.as_object() {
        if let Some(required) = schema["required"].as_array() {
            for name in required.iter().filter_map(Value::as_str) {
                if !object.contains_key(name) {
                    diagnostics.push(schema_error(
                        text,
                        offset,
                        value,
                        format!("Missing required property: {name}"),
                    ));
                }
            }
        }
        for (name, child) in object {
            if schema["additionalProperties"] == false && schema["properties"].get(name).is_none() {
                diagnostics.push(schema_error(
                    text,
                    offset,
                    value,
                    format!("Unexpected property: {name}"),
                ));
            }
            if let Some(property_schema) = schema["properties"].get(name) {
                let key = serde_json::to_string(name).unwrap();
                let child_offset = text[offset..]
                    .find(&key)
                    .map(|start| offset + start + key.len())
                    .and_then(|start| text[start..].find(':').map(|colon| start + colon + 1))
                    .map(|start| start + text[start..].len() - text[start..].trim_start().len())
                    .unwrap_or(offset);
                validate_value(child, property_schema, text, child_offset, diagnostics);
            }
        }
    }
    if let Some(items) = value.as_array()
        && !schema["items"].is_null()
    {
        let mut search = offset + 1;
        for item in items {
            let start = text[search..]
                .find(|character: char| !character.is_whitespace() && character != ',')
                .map(|relative| search + relative)
                .unwrap_or(offset);
            validate_value(item, &schema["items"], text, start, diagnostics);
            let mut parsed =
                serde_json::Deserializer::from_str(&text[start..]).into_iter::<Value>();
            let _ = parsed.next();
            search = start + parsed.byte_offset();
        }
    }
}

fn schema_error(text: &str, offset: usize, value: &Value, message: String) -> Diagnostic {
    let start = position_at(text, offset);
    let remaining = &text[offset..];
    let length = if value.is_object() || value.is_array() {
        1
    } else if remaining.starts_with('"') {
        let mut escaped = false;
        remaining
            .char_indices()
            .skip(1)
            .find_map(|(index, character)| {
                if escaped {
                    escaped = false;
                    None
                } else if character == '\\' {
                    escaped = true;
                    None
                } else if character == '"' {
                    Some(index + 1)
                } else {
                    None
                }
            })
            .unwrap_or(1)
    } else {
        remaining
            .find(|character: char| character.is_whitespace() || ",]}".contains(character))
            .unwrap_or(remaining.len())
    };
    let end = position_at(text, offset + length);
    Diagnostic::new(
        Range::new(start, end),
        Some(DiagnosticSeverity::Error),
        None,
        None,
        Some("json-schema".into()),
        message.into(),
        None,
        None,
        None,
    )
}

fn position_at(text: &str, offset: usize) -> Position {
    let prefix = &text[..offset];
    Position::new(
        prefix.bytes().filter(|byte| *byte == b'\n').count() as u32,
        prefix
            .rsplit('\n')
            .next()
            .unwrap_or("")
            .encode_utf16()
            .count() as u32,
    )
}

fn document_diagnostics(text: &str, schema: Option<&Value>) -> Vec<Diagnostic> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return syntax_diagnostics(text);
    };
    let mut diagnostics = Vec::new();
    if let Some(schema) = schema {
        let offset = text.len() - text.trim_start().len();
        validate_value(&value, schema, text, offset, &mut diagnostics);
    }
    diagnostics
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
    async fn initialize(&self, params: InitializeParams) -> Result<InitializeResult> {
        *self.schema.lock().unwrap() = params
            .initialization_options
            .and_then(|options| options.get("schema").cloned());
        let mut result = InitializeResult::default();
        result.capabilities.completion_provider = Some(CompletionOptions::default());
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

    async fn completion(&self, params: CompletionParams) -> Result<Option<CompletionResponse>> {
        let documents = self.documents.lock().unwrap();
        let Some(text) = documents.get(&params.text_document_position_params.text_document.uri)
        else {
            return Ok(None);
        };
        let Some(offset) = byte_offset(text, params.text_document_position_params.position) else {
            return Ok(None);
        };
        let Some((path, mut present)) = find_object_at_cursor(text, offset) else {
            return Ok(None);
        };
        let schema = self.schema.lock().unwrap();
        let Some(mut current) = schema.as_ref() else {
            return Ok(None);
        };
        if let Ok(value) = serde_json::from_str::<Value>(text) {
            let mut object = &value;
            for key in &path {
                object = if key == "[]" {
                    &object[0]
                } else {
                    &object[key]
                };
            }
            if let Some(keys) = object.as_object() {
                present.extend(keys.keys().cloned());
            }
        }
        for key in path {
            current = if key == "[]" {
                &current["items"]
            } else {
                &current["properties"][&key]
            };
        }
        let items = current["properties"]
            .as_object()
            .map(|properties| {
                properties
                    .iter()
                    .filter(|(name, _)| !present.contains(name))
                    .map(|(name, property)| CompletionItem {
                        label: name.clone(),
                        kind: Some(CompletionItemKind::Property),
                        detail: property["description"].as_str().map(str::to_owned),
                        insert_text: Some(format!("\"{name}\": ")),
                        ..Default::default()
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Some(CompletionResponse::CompletionItemList(items)))
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        let document = params.text_document;
        let diagnostics =
            document_diagnostics(&document.text, self.schema.lock().unwrap().as_ref());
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
            document_diagnostics(text, self.schema.lock().unwrap().as_ref())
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
            document_diagnostics(text, self.schema.lock().unwrap().as_ref())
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
        schema: Mutex::new(None),
    });
    Server::new(stdin, stdout, socket).serve(service).await;
}
