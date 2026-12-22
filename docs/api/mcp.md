# ActaZ MCP Server (Somente Leitura)

ActaZ exposes the assistant's read-only tool catalogue over a stateless HTTP **Model Context Protocol (MCP)** endpoint at `POST /mcp` ([ADR 0084](../adr/0084-mcp-read-only-server.md)).

The MCP server is **off by default** for every firm, is **strictly read-only** (no write or proposal tools), enforces the token owner's **live RBAC permissions**, and **unconditionally excludes sealed cases (*segredo de justiça*, Art. 189 CPC)**—even for firm Administrators.

## 1. Prerequisites & Setup

### Step 1 — Administrator Opt-In

1. Sign in as a firm Administrator (`adm.users.manage`) and open **`/adm/api`**.
2. Review the LGPD notice and enable the **Servidor MCP (somente leitura)** switch with explicit acknowledgment (`POST /adm/api/mcp` with `{"enabled": true, "acknowledged": true}`).
   - While disabled, all requests to `POST /mcp` return `403 Forbidden`.
   - Administrators can disable MCP at any time (`{"enabled": false}`), immediately blocking all clients.

### Step 2 — Create a Personal Access Token (`mcp:read`)

1. On `/adm/api`, create a new Personal Access Token with the **`mcp:read`** scope (`Servidor MCP (somente leitura)`).
2. Copy the plaintext token (`actaz_pat_<prefix>_<secret>`) once; it is never shown again.
3. The token inherits the creator's **live** RBAC permissions on every `tools/list` and `tools/call`. Demoting, suspending, or removing the user immediately narrows or revokes access.
4. `mcp:read` cannot access `/api/v1/*` endpoints, and `/api/v1/*` scopes cannot access `/mcp`.

## 2. Endpoint, Headers & Protocol Revisions

- **URL:** `https://<your-actaz-domain>/mcp`
- **Method:** `POST` (stateless JSON-RPC 2.0)
- **Authentication:** `Authorization: Bearer actaz_pat_<prefix>_<secret>`
- **Content-Type:** `application/json`
- **Supported `MCP-Protocol-Version` revisions:**
  - `2026-07-28` (default — stateless `server/discover`, `tools/list`, `tools/call`, `ping`)
  - `2025-11-25` (`initialize`, `notifications/initialized`, `tools/list`, `tools/call`, `ping`)
  - `2025-06-18` (`initialize`, `notifications/initialized`, `tools/list`, `tools/call`, `ping`)
- **Response headers:** Every response includes `Cache-Control: private, no-store` and `MCP-Protocol-Version`.
- **Rate limits:** `120 req/min` per token and `600 req/min` per firm (`429 Too Many Requests` with `Retry-After`).
- **Origin guard:** CLI and desktop clients omitting `Origin` are allowed. Browser requests carrying an `Origin` header must match the exact configured `APP_URL` origin (or an explicit `MCP_ALLOWED_ORIGINS` entry); foreign or malformed origins receive `403 Forbidden`.

## 3. Client Configuration Examples

### Claude Code

```sh
claude mcp add --transport http actaz https://<your-actaz-domain>/mcp \
  --header "Authorization: Bearer ${ACTAZ_MCP_TOKEN}"
```

### Claude Desktop (`claude_desktop_config.json`)

Using a Streamable HTTP / remote MCP bridge (such as `mcp-remote`) with your `mcp:read` PAT stored in an environment variable:

```json
{
  "mcpServers": {
    "actaz": {
      "command": "npx",
      "args": [
        "-y",
        "mcp-remote",
        "https://<your-actaz-domain>/mcp",
        "--header",
        "Authorization: Bearer ${ACTAZ_MCP_TOKEN}"
      ],
      "env": {
        "ACTAZ_MCP_TOKEN": "actaz_pat_<prefix>_<secret>"
      }
    }
  }
}
```

## 4. `curl` Examples

### Protocol `2026-07-28` (Stateless Discovery, Listing & Tool Call)

```sh
# 1. Discover server capabilities
curl -sS -X POST "https://<your-actaz-domain>/mcp" \
  -H "Authorization: Bearer ${ACTAZ_MCP_TOKEN}" \
  -H "Content-Type: application/json" \
  -H "MCP-Protocol-Version: 2026-07-28" \
  -d '{"jsonrpc":"2.0","id":1,"method":"server/discover"}'

# 2. List permitted read-only tools
curl -sS -X POST "https://<your-actaz-domain>/mcp" \
  -H "Authorization: Bearer ${ACTAZ_MCP_TOKEN}" \
  -H "Content-Type: application/json" \
  -H "MCP-Protocol-Version: 2026-07-28" \
  -d '{"jsonrpc":"2.0","id":2,"method":"tools/list"}'

# 3. Call a read-only tool (e.g. open deadlines for the next 7 days)
curl -sS -X POST "https://<your-actaz-domain>/mcp" \
  -H "Authorization: Bearer ${ACTAZ_MCP_TOKEN}" \
  -H "Content-Type: application/json" \
  -H "MCP-Protocol-Version: 2026-07-28" \
  -d '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"listar_prazos_abertos","arguments":{"days":7}}}'
```

### Protocol `2025-11-25` (`initialize` Handshake)

```sh
# 1. Initialize handshake
curl -sS -X POST "https://<your-actaz-domain>/mcp" \
  -H "Authorization: Bearer ${ACTAZ_MCP_TOKEN}" \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"curl","version":"1.0"}}}'

# 2. Send initialized notification (returns 202 Accepted)
curl -sS -i -X POST "https://<your-actaz-domain>/mcp" \
  -H "Authorization: Bearer ${ACTAZ_MCP_TOKEN}" \
  -H "Content-Type: application/json" \
  -H "MCP-Protocol-Version: 2025-11-25" \
  -d '{"jsonrpc":"2.0","method":"notifications/initialized"}'
```

## 5. Security, Secrecy & LGPD Notes

- **Unconditional sealed-case exclusion:** Cases marked `is_sealed = true` (Art. 189 CPC) and any deadlines, publications, hearings, documents, obligations, time entries, or financial titles linked to them are never returned over MCP, even when authenticated with an Administrator's PAT. Direct lookups by `legal_case_id` return a uniform not-found error without revealing existence.
- **No write/proposal tools, external connectors, or credentials:** Proposal tools (`propose_*`), external DMS connectors (`buscar_arquivos_externos`), court credentials, ICP-Brasil certificates, user management, and security settings are never exposed (28 strictly local read-only tools).
- **Zero outbound LLM or connector calls:** MCP calls never invoke Gemini, external LLM providers, or Microsoft Graph; `buscar_documentos` uses cursor-paginated lexical search over non-sealed indexed chunks.
- **IDs-only audit log:** Every `tools/call` is recorded in `activity_log` (`mcp.tool_called`) with `token_id`, `tool_name`, `outcome`, and (when open and non-sealed) `legal_case_id`—never raw arguments, queries, PII, or output text.
- **LGPD controller responsibility:** Data returned by MCP leaves ActaZ's in-app redaction gate (ADR 0075) and is processed by the external AI client configured by the firm. Only enable MCP after reviewing your AI client provider's data-processing and international transfer terms (LGPD Arts. 7, 33, 39).
