# ADR 0084: Read-Only MCP Server Over the Assistant Tool Catalogue

- **Status:** Accepted
- **Date:** 2026-12-22
- **Issue:** [#397](https://github.com/luisfelipeluis49/actaz/issues/397)
- **Related:** [ADR 0004](0004-rbac-profiles-and-permissions.md) (Two-tier RBAC), [ADR 0014](0014-sealed-cases-encryption-at-rest.md) (Sealed cases encryption), [ADR 0048](0048-agent-runtime.md) (Agent runtime), [ADR 0075](0075-pii-redaction-gate.md) (PII redaction gate), [ADR 0078](0078-public-api-tokens-and-webhooks.md) (Public API PATs & sealed-case exclusion), [ADR 0083](0083-agent-panel-api-and-run-control.md) (Unified tool catalogue)

## Context

Law firms using external AI clients (Claude Desktop, Claude Code, IDE assistants, or custom MCP clients) want read-only access to the same grounded operational lookups that ActaZ's in-app assistant already exposes—case summaries, deterministic deadlines, publications, hearings, CRM contacts, financial summaries, calculators, and federal legislation/authority corpora—without duplicating business logic, weakening RBAC or multi-tenant isolation, or ever leaking *segredo de justiça* (Art. 189 CPC).

Unlike the in-app ERP assistant, which sends prompts exclusively through ActaZ's PII redaction gate (ADR 0075) to a single firm-approved Gemini configuration, an MCP server returns structured tool outputs directly to whatever external AI client the user connects. That difference carries explicit LGPD controller responsibilities and requires strict opt-in and secrecy boundaries.

## Decision

### 1. Firm Opt-In (Off by Default) & Dedicated PAT Scope

- **Firm-level switch:** `firms` gains `mcp_enabled BOOLEAN NOT NULL DEFAULT FALSE`, `mcp_enabled_at TIMESTAMPTZ NULL`, and `mcp_enabled_by BIGINT NULL REFERENCES users(id) ON DELETE SET NULL`. `POST /adm/api/mcp` is restricted to firm administrators (`adm.users.manage` via `OutboundWebhookPolicy::manage`). Enabling MCP requires explicit confirmation (`acknowledged = true`); otherwise the endpoint returns `422` in `pt-BR`. Toggling logs `mcp.enabled` / `mcp.disabled` to `activity_log` with IDs only. Member removal clears `firms.mcp_enabled_by`.
- **Dedicated PAT scope (`mcp:read`):** `src/services/public_api/scopes.rs` adds `mcp:read`, grantable to active firm members who hold at least one view/read permission used by exposed `Read` tools. Existing `/api/v1/*` routes never accept `mcp:read` as a substitute for their own scopes, and `POST /mcp` strictly requires `mcp:read` (`403` when missing).
- **Live RBAC enforcement:** Every `tools/list` and `tools/call` re-loads the token owner's active `firm_user` membership and live permission set. Demoting, suspending, or removing a member narrows or blocks MCP access immediately.
- **Rate limits & transport hardening:** `POST /mcp` reuses Public API PAT Bearer authentication (constant-time SHA-256 verification) and enforces the same per-token (`120 req/min`) and per-firm (`600 req/min`) rate limits (`429` with `Retry-After`). Every response—including errors—carries `Cache-Control: private, no-store` and `MCP-Protocol-Version`.
- **Origin guard & raw header validation:** `POST /mcp` extracts the raw `http::Request<axum::body::Body>` and inspects raw header collections (`headers.get_all(...)`) before reading any body bytes. Duplicate or non-ASCII `Origin` headers are rejected with `403`, and duplicate, empty, or non-ASCII `MCP-Protocol-Version` headers are rejected with `400`. Requests without an `Origin` header (CLI / desktop clients) are accepted; otherwise `Origin` MUST match the exact normalized origin (`scheme://host[:port]`) of `APP_URL` or an explicit `MCP_ALLOWED_ORIGINS` entry. Body size is strictly capped at 256 KiB (`413`) without ever invoking multipart upload parsing.

### 2. Stateless HTTP JSON-RPC 2.0 & Supported Protocol Revisions

- `POST /mcp` is mounted outside web session/CSRF middleware with a 256 KiB body limit and stateless JSON-RPC 2.0 semantics:
  - **`2026-07-28`** (default): `server/discover`, `tools/list`, `tools/call`, `ping`.
  - **`2025-11-25`** and **`2025-06-18`**: `initialize` handshake (negotiating `protocolVersion`), `notifications/initialized` (`202 Accepted`), `tools/list`, `tools/call`, `ping`.
- Unsupported `MCP-Protocol-Version` headers or `initialize.params.protocolVersion` values return HTTP `400` with a JSON-RPC error listing supported revisions. Unknown JSON-RPC methods return standard `-32601` (`Method not found`).

### 3. Read-Only Catalogue Adapter & Zero Outbound LLM Calls

- `src/services/mcp/catalog.rs` reads directly from `agent_runtime::tools::catalog()`, strictly filtering to `spec.effect == ToolEffect::Read` and applying a defensive module/name exclusion list so external DMS connectors (`arquivos_externos` / `buscar_arquivos_externos`), credentials, certificates, users, security policies, tokens, webhooks, and `ToolEffect::Propose` tools can never be listed or executed over MCP (28 strictly local read-only tools).
- `tools/list` emits MCP `name`, `title`, `description`, `inputSchema`, and `annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false }`.
- `src/services/mcp/execute.rs` executes tools with a `DisabledMcpProvider` sentinel (returning `LlmError::NotConfigured` on both `complete` and `embed`), passes `NoNetworkConnectorTransport` as defense in depth, and routes `buscar_documentos` through `rag::search_lexical` (cursor-paginated lexical matching over firm-scoped decrypted chunks after SQL sealed-case filtering and fail-closed Rust visibility checks). An MCP request never makes outbound LLM, embedding, or external connector network calls.

### 4. Unconditional Sealed-Case Exclusion (Art. 189 CPC)

Matching [ADR 0078](0078-public-api-tokens-and-webhooks.md) §2, sealed cases (`is_sealed = true`) are **unconditionally excluded** from every MCP tool—even when the PAT belongs to an Administrator or a member on the case's allowlist:

- `ToolContext.unsealed_only = true` is set for every MCP invocation (internal ERP runs keep `unsealed_only = false`).
- Direct case-ID lookups (`get_case_summary`, `list_case_deadlines`, `list_case_publications`, `list_case_documents`, `documentos_exigidos`, `get_case_financial_summary`, `listar_audiencias` with `legal_case_id`, `buscar_documentos` with `legal_case_id`) return the exact same uniform `"Processo não encontrado."` (`isError: true`) response for missing, cross-firm, and sealed cases—never a `"Processo restrito"` placeholder that would reveal existence.
- Case search (`buscar_processos`) queries strictly `is_sealed = false` via `case_context::search_open_cases` and never matches sealed cases even by exact CNJ number.
- Cross-case list and aggregate tools (`listar_prazos_abertos`, `listar_publicacoes_novas`, `listar_audiencias`, `listar_processos_parados`, `listar_agenda`, `listar_vencimentos`, `resumo_financeiro`, `listar_titulos_abertos`, `resumo_horas`, `buscar_documentos`) filter out sealed cases and sealed-case-linked records unconditionally (including invoice receivables whose `invoice_items` reference sealed or non-visible cases via snapshot, `time_entries`, or `case_expenses`) and suppress `restricted_count` (`0`) so even counts cannot leak sealed-case existence.

### 5. IDs-Only Audit Trail

Every `tools/call` attempt (including unknown, proposal, denied, not-found, and error calls) writes an `mcp.tool_called` entry to `activity_log` containing **only** `token_id`, `tool_name` (`"unknown"` for unrecognised names), `outcome` (`"ok" | "denied" | "not_found" | "error"`), and `legal_case_id` solely when the requested case was verified open and non-sealed in the caller's firm. Raw arguments, search queries, PII, and tool outputs are never logged.

## Consequences — LGPD & Data Protection

- **Bypass of ADR 0075 redaction gate:** Tool outputs returned over `POST /mcp` contain real firm operational data (non-sealed case titles, party names, deadlines, contact names, financial summaries) delivered directly to the external AI client. Unlike ActaZ's in-app Gemini integration (ADR 0075), ActaZ does **not** redact PII before returning MCP tool payloads, because the client's human user is explicitly requesting those records through their own authenticated client.
- **Controller responsibility (LGPD Arts. 7, 33, 39):** By opting in at `/adm/api`, the law firm—as data controller (*controlador*)—acknowledges that operational data retrieved via MCP will be processed by whichever external AI client and model provider its members connect, and assumes responsibility for verifying contractual privacy terms, data-retention settings, and international transfer safeguards (Art. 33 LGPD) with those third-party AI providers.
- **Strict boundary preserved:** Sealed cases (*segredo de justiça*, Art. 189 CPC), `sigiloso` Vault documents, court credentials, ICP-Brasil certificates, and anonymized contacts remain unconditionally unreachable via MCP.
- **Read-only guarantee:** No MCP tool can create, update, delete, or even record an agent proposal; write workflows remain exclusively inside the authenticated ERP UI with human approval.
