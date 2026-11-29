# JSON LSP MVP

## Overview

Validate JSON even when no schema applies. When a schema applies, check required properties, types, enums, and other supported schema constraints. Suggest properties for the object at the cursor, omitting properties already present. Schema selection and remote schema loading are separate configuration decisions; they are not LSP message types.

For this MVP, pass one inline JSON Schema for the session as `initializationOptions.schema` in `initialize`. Without it, the server checks JSON syntax only. Supported validation keywords are `type`, `enum`, `required`, `properties`, `items`, `minimum`, `minLength`, and `additionalProperties: false`. Remote schemas and per-file schema selection are not supported.

## Messages

### `initialize` (client → server)

Start the session. Return capabilities for document synchronization and completion.

### `initialized` (client → server)

Notify the server that initialization is complete.

### `shutdown` (client → server)

Request a graceful shutdown; the server responds but waits for `exit`.

### `exit` (client → server)

Terminate the server process.

### `textDocument/didOpen` (client → server)

Store the document text and publish initial diagnostics.

### `textDocument/didChange` (client → server)

Apply changes to the stored text and publish updated diagnostics.

### `textDocument/didSave` (client → server)

Recheck the saved document and publish updated diagnostics.

### `textDocument/didClose` (client → server)

Forget the document and clear its diagnostics by publishing an empty list.

### `textDocument/publishDiagnostics` (server → client)

Send ranged JSON syntax and schema-validation errors. Send an empty list when errors are fixed.

### `textDocument/completion` (client → server → client)

Request suggestions at the cursor; return applicable schema property names and descriptions.
