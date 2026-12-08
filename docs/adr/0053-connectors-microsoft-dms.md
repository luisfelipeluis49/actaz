# ADR 0053: External Document Connectors (Microsoft 365 & DMS)

- **Status:** Accepted
- **Date:** 2026-12-05
- **Issue:** [#58](https://github.com/luisfelipeluis49/actaz/issues/58)
- **Related:** [ADR 0047](0047-vault.md) (Vault), [ADR 0048](0048-agent-runtime.md) (Agent runtime), [ADR 0049](0049-rag-and-firm-memory.md) (RAG), #53 (Plan approval)

## Context

Brazilian law firms using ActaZ frequently store working drafts, client files, and firm libraries in Microsoft 365 (OneDrive and SharePoint document libraries). The ERP Vault and the `documentos` ERP agent need a controlled, auditable way to browse/search those external sources and import selected documents into the encrypted Vault without exposing credentials, bypassing firm/case confidentiality, or leaking file contents to LLMs.

Dedicated legal DMS products (iManage Work, NetDocuments) are also common in larger firms, but require partner/ISV credentials and tenant onboarding agreements that are not available in this milestone.

## Decision

### 1. Connector Abstraction (`src/services/connectors/`)

- `DocumentConnector` defines a provider-neutral async trait (returning pinned boxed futures) covering:
  - `list_items`: browse or search files and folders visible to the requesting user.
  - `get_item`: fetch metadata (`drive_id`, `item_id`, `name`, `path`, `mime_type`, `size_bytes`, `etag`, `modified_at`).
  - `download_bytes`: download file bytes up to `vault::MAX_DOCUMENT_BYTES` (10 MiB).
- All HTTP requests (OAuth token exchange/refresh and Microsoft Graph API calls) go through an injectable `ConnectorTransport` trait.
  - Production uses `ReqwestConnectorTransport` with explicit timeouts, streaming chunked response reads that abort with `ConnectorError::TooLarge` as soon as `max_response_bytes` is exceeded (preventing unbounded buffering on chunked or lying `Content-Length` responses), and `Policy::none()` with a manual 3-hop `GET` redirect loop.
  - **Redirect allowlist & SSRF/token protection:** Redirects are restricted to at most 3 hops, HTTPS-only, and allowlisted Microsoft download/API hosts (`graph.microsoft.com`, `*.sharepoint.com`, `*.1drv.com`, `*.microsoftpersonalcontent.com`, `*.onedrive.com`, `*.office.net`, `*.svc.ms`). IP literals, loopback, link-local, and private/internal hostnames are rejected. On any cross-origin redirect (e.g., `/content` redirecting to a pre-authenticated CDN URL), the `Authorization` header is explicitly stripped.
  - Tests (`APP_ENV=testing`) default to `NoNetworkConnectorTransport` (fail-closed) or a scripted fake transport/connector so tests never touch the network.

### 2. Firm Enablement & Entra App Registration

- The Entra ID application credentials are deployment-level environment variables: `MICROSOFT_CLIENT_ID`, `MICROSOFT_CLIENT_SECRET`, and `MICROSOFT_TENANT` (default `organizations`), read via `crate::config::services::MicrosoftConnector`.
- A firm administrator must explicitly enable **Microsoft 365** in `/adm/site-identity` (`POST /adm/site-identity/{firm_id}/microsoft-connector`), recording `microsoft_connector_confirmed_on` and `microsoft_connector_confirmed_by` in `firms.public_site_identity` and guarded by `microsoft_connector_revision` against stale tabs (matching the "IA no ERP" pattern in ADR 0048).
- When deployment config is missing or the firm toggle is off, connector pages render a pt-BR "não configurado" state and no outbound Microsoft call is made.
- Disabling the firm toggle deletes all `connector_connections` and `connector_oauth_states` rows for that firm in the same database transaction.

### 3. Per-User Delegated OAuth 2.0 + PKCE (Why Application Permissions Are Not Used)

- Each user connects their own Microsoft account using **OAuth 2.0 Authorization Code + PKCE (S256)** with minimal **delegated** scopes:
  `Files.Read.All Sites.Read.All offline_access User.Read`.
- **Why application permissions are NOT used:** Application-level Graph permissions (`Files.Read.All` / `Sites.Read.All` app-only) would grant the ActaZ backend tenant-wide access to every partner's, associate's, and HR/admin OneDrive and SharePoint site regardless of the requesting user's Microsoft ACLs. Delegated permissions ensure Microsoft Entra & SharePoint enforce the user's own access boundaries, preserve per-user audit attribution in Microsoft 365, and respect least privilege under EOAB/LGPD.
- `state` is random, bound to `(session_id_hash, user_id, firm_id)`, single-use, and expires after 10 minutes (`connector_oauth_states`).
- `access_token`, `refresh_token`, `account_label`, and PKCE `code_verifier` are encrypted at rest with `laravel::crypt::Encrypted<String>` (AES-256-GCM under `APP_KEY`) and rotated by `sealed:rotate-keys`. They are never logged or sent to any LLM.
- Expired access tokens are refreshed automatically; an `invalid_grant` response marks the connection `reconnect_required` ("reconectar") and records a `refresh_failed` audit event.
- Users can disconnect at any time (deleting their tokens), and `services::member_removal::remove` deletes all connector tokens and OAuth states for the removed member.
- Access requires the `conectores.usar` permission (seeded and granted to `Administrator` by default).

### 4. Browse, Import into Vault, and RAG

- `/erp/juridico/arquivos-externos` renders with Inertia `encrypt_history(true)` and `Cache-Control: private, no-store`.
- Imports (`POST /erp/juridico/arquivos-externos/importar`, protected by `secure_upload_csrf`) stream/read bytes into memory bounded by `MAX_DOCUMENT_BYTES` (10 MiB) with **no plaintext temporary files**, then call `vault::import_external_bytes`.
- `vault::import_external_bytes` applies the same `vault::sniff_mime` (PDF, JPEG, PNG) and 10 MiB limit, encrypts title and content before storage, checks `LegalCase::find_visible` + `LegalCasePolicy::view` (returning 404 on hidden/cross-firm cases) and `ContactPolicy::view_any`, and dispatches `IndexRagSource`.
- `vault_documents` stores `(external_connector, external_drive_id, external_item_id, external_etag)` with a partial unique index (`WHERE deleted_at IS NULL AND external_connector IS NOT NULL`) so re-importing an unchanged `eTag` is idempotent. External filenames are never stored in plaintext.

### 5. Agent Tool (`buscar_arquivos_externos`)

- Registered on `SubagentType::Documentos` in `src/services/agent_runtime/registry.rs`.
- Searches the requesting user's connected Microsoft 365 sources and returns **metadata only** (`name`, `path`, `modified_at`, `opaque_ref`, `size_bytes`). File contents are never returned to the LLM.
- Without an active connection, returns a pt-BR `"não conectado"` result.
- Agents never import directly; proposing an import via `#53` (`importar_arquivo_externo`) will be wired in a follow-up commit once PR #160 merges.

### 6. Auditability (`connector_audit_logs`)

- Firm-scoped, append-only table (protected by `BEFORE UPDATE OR DELETE OR TRUNCATE` trigger) recording `connect`, `disconnect`, `refresh_failed`, `agent_search` (without plaintext query text), and `import` (user, timestamp, source IDs, eTag, resulting `vault_document_id`).

### 7. LGPD & Legal DMS Evaluation (iManage Work / NetDocuments)

- **LGPD:** Microsoft 365 acts as the law firm's existing cloud processor/controller relationship; documents remain in the firm's own Microsoft 365 tenant until a user explicitly imports a specific file into ActaZ's encrypted Vault. Only OAuth tokens for the user's delegated session are stored in ActaZ (encrypted at rest, deleted on disconnect, firm toggle-off, or member removal).
- **iManage Work & NetDocuments:** Both expose REST APIs with OAuth 2.0 Authorization Code + PKCE and delegated user scopes, plus drive/workspace/folder/document hierarchies and eTag/version identifiers. They fit cleanly behind `DocumentConnector` as `IManageConnector` and `NetDocumentsConnector` once partner ISV client credentials are provisioned.

## Consequences

- Microsoft 365 integration is zero-trust by default: disabled until configured in `.env`, confirmed by a firm admin, granted via `conectores.usar`, and authorized per user via delegated OAuth + PKCE.
- All Vault encryption, sealed-case visibility, RAG indexing, and key rotation guarantees apply automatically to imported documents.
