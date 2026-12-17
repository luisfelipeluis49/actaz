# AGENTS port: stand-ins and gaps

Module AGENTS of issue #288 (LLM agent runtime, plan approval, RAG, routing, PII redaction gate, tool and citation logging, audits). Rows are tracked in [test-map.md](contract/test-map.md).

## Ported so far

- `services/agents`: provider-agnostic types, the `Provider` interface, the typed `Error` kinds and the deterministic `Fake`.
- `services/piiredaction`: the redaction gate (recognizers, placeholder map, `Wrap`). Placeholder numbering walks JSON objects in document order, as Rust does (`serde_json` has `preserve_order` through `indexmap`).
- `services/rag`: `ChunkText`, `NormalizeL2`, `FormatPgvector`, `ExtractText` (plain text, text PDFs, DOCX through the central directory).

## Stand-ins

- **Source-scan guards** (`tests/llm_redaction_guard.rs`) read Go sources (`services/piiredaction/guard_test.go`). Rust bans `tracing::`/`println!`; Go bans `log`, `log/slog`, `fmt.Print*`, `fmt.Fprint*` and `println(` in `services/agents`, `services/agentruntime` and `services/piiredaction`. The Rust `PlaceholderMap` has no `Debug`/`Clone`/`Serialize`; Go cannot forbid `%v` on a struct, so the guard bans `String`, `GoString`, `Format`, `MarshalJSON`, `MarshalText` and `Clone` methods on it, and its fields are unexported.
- **UTF-8 repair**: Rust `String::from_utf8_lossy` replaces each maximal invalid subpart with one U+FFFD; Go `strings.ToValidUTF8` replaces a run of invalid bytes with one. Only differs for malformed text inside extracted PDFs and plain text.
- **DOCX XML**: Rust uses `xmlparser`; `services/rag/docx.go` has a small tokenizer with the same observable output for `w:t`, `w:tab`, `w:br`, `w:cr` and `w:p` (entities stay as written).
- **JSON numbers** inside tool arguments are copied verbatim by the redaction walk; Rust re-serialises through `serde_json::Number` (a float such as `1e3` would print as `1000.0`). No tool emits such numbers.
