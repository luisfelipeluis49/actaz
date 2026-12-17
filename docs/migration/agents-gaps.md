# AGENTS port: stand-ins and gaps

Module AGENTS of issue #288 (LLM agent runtime, plan approval, RAG, routing, PII redaction gate, tool and citation logging, audits). Rows are tracked in [test-map.md](contract/test-map.md).

## Ported so far

- `services/agents`: provider-agnostic types, the `Provider` interface, the typed `Error` kinds and the deterministic `Fake`.
- `services/piiredaction`: the redaction gate (recognizers, placeholder map, `Wrap`). Placeholder numbering walks JSON objects in document order, as Rust does (`serde_json` has `preserve_order` through `indexmap`).
- `services/agents` (Gemini): `GeminiProvider` over an injected `Transport`; `services/piiredaction/factory.go` is the only place it is built, always wrapped.
- `services/agentkind` (subagent registry) and `services/agentrouting` (`Select`, the optional classifier, monthly usage and usage events); `POST /adm/site-identity/{firm_id}/ai-limits` (`handlers/siteidentity/ailimits.go`, `sitesettings.SetAILimits`).
- `services/agentbridge`: adapters from the redacting provider to the website assistant (`siteassistant.Provider`) and document validation (`docvalprovider.Provider`); `services.New` installs them when Gemini is configured.
- `services/rag`: `ChunkText`, `NormalizeL2`, `FormatPgvector`, `ExtractText` (plain text, text PDFs, DOCX through the central directory).

## Stand-ins

- **Source-scan guards** (`tests/llm_redaction_guard.rs`) read Go sources (`services/piiredaction/guard_test.go`). Rust bans `tracing::`/`println!`; Go bans `log`, `log/slog`, `fmt.Print*`, `fmt.Fprint*` and `println(` in `services/agents`, `services/agentruntime` and `services/piiredaction`. The Rust `PlaceholderMap` has no `Debug`/`Clone`/`Serialize`; Go cannot forbid `%v` on a struct, so the guard bans `String`, `GoString`, `Format`, `MarshalJSON`, `MarshalText` and `Clone` methods on it, and its fields are unexported.
- **UTF-8 repair**: Rust `String::from_utf8_lossy` replaces each maximal invalid subpart with one U+FFFD; Go `strings.ToValidUTF8` replaces a run of invalid bytes with one. Only differs for malformed text inside extracted PDFs and plain text.
- **DOCX XML**: Rust uses `xmlparser`; `services/rag/docx.go` has a small tokenizer with the same observable output for `w:t`, `w:tab`, `w:br`, `w:cr` and `w:p` (entities stay as written).
- **JSON numbers** inside tool arguments are copied verbatim by the redaction walk; Rust re-serialises through `serde_json::Number` (a float such as `1e3` would print as `1000.0`). No tool emits such numbers.
- **Gemini transport**: Rust marks the key `HeaderValue` sensitive; Go carries it as `agents.Secret`, which prints as `Sensitive`, and only the transport calls `Reveal()`. `HTTPTransport` uses `net/http` with redirects off; the fail-closed `NoNetworkTransport` panics like the Rust `NoNetworkGeminiTransport`.
- **`services/agents` file count**: Rust keeps exactly two files; the Go port splits the provider over several files to obey the 500-line and 20-line limits, so the guard lists the allowed files instead of counting.
- **AI limits endpoint**: the Go form rejects body keys it does not declare (`strictform`, as the other site-identity forms do); Rust ignored unknown keys. The Rust handler also takes the CRM funnel advisory lock before reading the firm; the Go port takes the same `FOR UPDATE` row lock as `SetAssistant`, which serialises the only writers of the identity.
- **Provider wiring under test**: Rust binds a fail-closed `NoNetworkGeminiTransport` in the testing environment. `services.New` leaves `SiteAssistant` and `DocumentValidator` nil when `APP_ENV=testing`, so a test must install a scripted provider (as the existing site and docs tests do) and cannot reach the network by accident.
- **Document validation routing**: the Go `docvalidation` package sends the fast tier directly; the Rust service also calls `agent_routing::select` and records an `ai_usage_events` row. `agentrouting.RecordUsageEvent` exists for that wiring and is not connected yet (see Unmapped).

## Not ported yet (96 of the 144 rows)

These need subsystems with no Go counterpart; each row stays blank in test-map.md until its subsystem lands.

| Rows | Needs |
| --- | --- |
| `agent_runtime.rs` (26), `agent_routing.rs` (6), `pii_redaction_runtime.rs` (5), `multimodal_input.rs` (11) | agent models (`agent_sessions`, `agent_runs`, `agent_messages`, plans, proposals, tool-call logs), `services/agentruntime` (runner, tools, case context, proposals, key rotation), `RunAgentSession` job, `/erp/juridico/agentes*` handlers and the audit exports, Inertia pages `Erp/Law/Assistente*`. Register the job in `bootstrap.Options`. |
| `rag_memory.rs` (7), `pii_redaction_services.rs` (4: rag index, rag query, two transcription rows), `llm_path_guard.rs` (1) | `services/rag` search and indexing over `rag_chunks`/`firm_memories` (the chunking and extraction helpers are done), the firm-memory handlers, the Vault transcription job. |
| `whatsapp_assistant.rs` (18), `pii_redaction_whatsapp.rs` (2) | WhatsApp assistant and webhook processing (`src/services/whatsapp`). |
| `connectors.rs` (14) | Microsoft 365 connector (`src/services/connectors`) and its OAuth flow. |
| `llm_redaction_guard.rs` (2) | The jobs that must build their provider through `piiredaction.Resolve` (`runtime_overrides_are_wrapped_before_use`, `only_the_gate_and_the_factory_decide_what_the_provider_sees`); the guard needs the run, WhatsApp and RAG paths to exist. |

Hooks already in place for the next slices: `agentrouting.Select`/`Classify`/`LoadUsage`/`RecordUsageEvent` (the runtime and transcription paths call them), `agentkind` (the registry the tools use), `piiredaction.Resolve` (every job obtains its provider through it), `rag.ChunkText`/`ExtractText`/`NormalizeL2`.
