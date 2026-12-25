# ADR 0078: Public API — Personal Access Tokens and Signed Outbound Webhooks

- **Status:** Accepted
- **Date:** 2026-12-19
- **Issue:** [#221](https://github.com/luisfelipeluis49/actaz/issues/221)
- **Related:** [ADR 0004](0004-rbac-profiles-and-permissions.md) (Two-tier RBAC), [ADR 0014](0014-sealed-cases-encryption-at-rest.md) (Sealed cases encryption), [ADR 0062](0062-user-lifecycle-revocation-sod.md) (Instant revocation)

## Context

Law firms integrating ActaZ with BI dashboards, ERPs, or workflow automation need read-only programmatic access to non-sealed operational data and real-time notifications when key legal events occur, without weakening multi-tenant isolation, RBAC, LGPD data minimization, or *segredo de justiça* (Art. 189 CPC).

## Decision

### 1. Personal Access Tokens (PATs)

- **Format & Storage:** Tokens are issued as `actaz_pat_<prefix>_<secret>` (12-char alphanumeric prefix + 48-char CSPRNG secret). Only `token_prefix` (indexed for O(1) lookup) and the lowercase hex SHA-256 digest `token_hash` (UNIQUE, 64 chars) are persisted in `personal_access_tokens`. The plaintext token is revealed once on creation or rotation via session flash (`revealed_token`) and never logged or stored. Verification compares digests in constant time (`subtle::ConstantTimeEq`).
- **RBAC-Bounded Scopes:** Every PAT scope maps to an existing RBAC permission:
  - `cases:read` → `law.cases.view`
  - `deadlines:read` → `law.cases.view`
  - `contacts:read` → `crm.contacts.view`
  - `hearings:read` → `law.cases.view`
  - `webhooks:manage` → `adm.users.manage`
  Token creation and rotation verify `requested_scopes ⊆ creator's live RBAC permissions` (rejecting escalation with `403`). Every API request re-checks the token's user has an active `firm_user` membership (`active = true`, `status = 'ativo'`, `removed_at IS NULL`) and still holds the required RBAC permission for the endpoint's scope. Demoting, suspending, or removing a user immediately narrows or blocks existing tokens.
- **Forbidden Privileged Actions:** PATs authenticate only stateless `/api/v1/*` routes. They are never accepted by session-authenticated `/adm/*`, `/seguranca/*`, `/erp/*`, or password/2FA/token-management routes; any attempt to use a Bearer PAT on privileged management endpoints is rejected (`401`/`403`).
- **Lifecycle:** Default expiry is **90 days** (configurable up to **365 days**). Tokens can be rotated atomically (`SELECT ... FOR UPDATE`, replacing prefix/hash and issuing a new plaintext once) by their owner, or revoked (`revoked_at = now()`) by their owner or a firm administrator. Member removal (`services::member_removal`) and revocation (`services::user_lifecycle::revoke_member_access`) revoke all active PATs for `(firm_id, user_id)`.
- **Rate Limits & Audit:** `/api/v1/*` enforces both a per-token limit (`120 req/min`) and a per-firm limit (`600 req/min`) via `laravel::rate_limit::attempt`, returning `429 Too Many Requests` with `Retry-After`. Token creation, rotation, revocation, and API usage are logged to `activity_log` (`api_token.created`, `api_token.rotated`, `api_token.revoked`, `api_token.used`) without ever logging token secrets or PII.

### 2. Sealed-Case Exclusion (Art. 189 CPC)

- Cases with `is_sealed = true` are **unconditionally excluded** from all Public API endpoints and all outbound webhooks, even if the token's owner is an administrator or on the case's allow-list:
  - `GET /api/v1/cases` omits sealed cases; `GET /api/v1/cases/{id}` returns `404` for sealed or cross-firm cases.
  - `GET /api/v1/deadlines` and `GET /api/v1/hearings` omit records linked to sealed cases.
  - `GET /api/v1/deadlines` gives at most 100 rows: the open deadlines first, the nearest fatal date on top, then the closed ones, the
    latest first. `meta` holds `total`, `limit` and `truncated` (#519).
  - `GET /api/v1/contacts` returns only minimal safe fields (`id`, `contact_type`, `is_company`, `status`, `source`, `name`, `created_at`, `updated_at`) and excludes anonymized contacts (`anonymized_at IS NOT NULL`).
  - Outbound webhook enqueueing skips any event whose linked case has `is_sealed = true`.

### 3. Signed Outbound Webhooks

- **IDs-Only Payload Contract:** Outbound webhooks never carry publication text, case titles, descriptions, or personal data. Every delivery body is strictly:
  ```json
  {
    "event": "case.created",
    "delivery_id": "550e8400-e29b-41d4-a716-446655440000",
    "firm_id": 42,
    "occurred_at": "2026-12-19T14:30:00Z",
    "resource_type": "legal_case",
    "resource_id": 108
  }
  ```
  Supported events: `case.created`, `case.updated`, `deadline.created`, `deadline.filed`, `publication.captured`, `hearing.scheduled`.
- **Signing & Secret Rotation:** Each webhook stores `signing_secret_encrypted` (`Encrypted<String>`, rotated by `sealed:rotate-keys`). Deliveries send:
  - `X-ActaZ-Timestamp: <unix_secs>`
  - `X-ActaZ-Delivery: <delivery_id>`
  - `X-ActaZ-Event: <event_name>`
  - `X-ActaZ-Signature: t=<unix_secs>,v1=<hex-hmac-sha256>` where the MAC is computed over `"{timestamp}.{raw_body}"`.
  During a 24-hour rotation grace window (`previous_secret_encrypted` + `previous_secret_expires_at`), the header appends a second `v1=<hex>` signature for the previous secret so receivers can cut over with zero downtime. Receivers enforce a **5-minute replay window** (`|now - timestamp| <= 300s`). See [docs/api/webhooks.md](../api/webhooks.md) for verification samples.
- **Connect-Time SSRF Guard & Transport:**
  - Only `https://` URLs without embedded credentials are accepted at registration and delivery time.
  - Before every connection, DNS is resolved and **every** resolved IP is checked to block IPv4 loopback (`127.0.0.0/8`), private (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`), link-local/metadata (`169.254.0.0/16`), CGNAT (`100.64.0.0/10`), multicast, broadcast, unspecified, documentation/reserved ranges, IPv6 loopback (`::1`), unique-local (`fc00::/7`), link-local (`fe80::/10`), multicast (`ff00::/8`), unspecified (`::`), and IPv4-mapped IPv6 addresses (`::ffff:0:0/96`, e.g. `::ffff:127.0.0.1`, `::ffff:169.254.169.254`).
  - Validated socket addresses are pinned on the HTTP client (`reqwest::ClientBuilder::resolve_to_addrs`) so DNS rebinding between check and connect cannot bypass the guard.
  - HTTP redirects are disabled (`Policy::none()`) and requests have a strict 10-second timeout.
  - In `APP_ENV=testing`, `NoNetworkWebhookTransport` is registered by default; tests inject a `FakeWebhookTransport`.
- **Retries, Rate Cap & Redelivery:** `DeliverOutboundWebhooks` runs every minute, atomically claims due deliveries with `FOR UPDATE SKIP LOCKED`, enforces a per-firm delivery rate cap (`120 deliveries/min`), and retries failed deliveries with exponential backoff (`1m`, `5m`, `15m`, `60m`) up to 5 attempts before marking `failed`. Administrators can manually trigger redelivery (`POST /adm/api/webhooks/{id}/deliveries/{delivery_id}/redeliver`) or rotate signing secrets (`POST /adm/api/webhooks/{id}/rotate-secret`).

## Consequences

- External integrations can safely consume ActaZ operational metadata and react to legal events without exposing *segredo de justiça* or PII over webhooks.
- Any RBAC downgrade or member offboarding immediately revokes API access.
- `outbound_webhooks.signing_secret_encrypted` and `previous_secret_encrypted` are included in `sealed:rotate-keys`.
