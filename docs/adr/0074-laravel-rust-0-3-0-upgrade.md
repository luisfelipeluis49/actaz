# ADR 0074: laravel-rust 0.3.0 upgrade

- **Status:** Accepted
- **Date:** 2026-12-10
- **Issue:** [#205](https://github.com/luisfelipeluis49/actaz/issues/205)
- **Related:** [ADR 0002](0002-stack-and-pinned-laravel-rust.md) (pinned framework version)

## Context

The project was pinned to `laravel-rust =0.1.4`. Releases 0.1.5 and 0.1.6 are patch releases with no upgrade notes. 0.2.0 and
0.3.0 carry breaking changes (upstream `docs/upgrade.md`). AGENTS.md section 2 requires an ADR for the upgrade and a review of the
bundled `docs/documentation.md` diff. The upgrade ships as one PR with two commits (0.1.4 to 0.2.0, then 0.2.0 to 0.3.0) so that
`make check` passes at each commit.

## Decision

Pin `laravel-rust = "=0.3.0"` and adapt the code as follows.

### Breaking changes applied

0.2.0:
- `laravel::db::migrations!` moved to module level: `laravel::db::migrations!(fn migrations = "database/migrations");` in `src/app.rs`,
  and `.with_migrations(migrations())`.
- Not in the upgrade notes: 0.2.0 stopped enabling serde_json `arbitrary_precision`. `json!(0.2_f32)` then serializes as
  `0.20000000298023224`, which changed the Gemini `temperature` on the wire (and `tests/llm_provider.rs`). `src/services/agents/gemini.rs`
  now sends the shortest decimal of the `f32` (`0.2`), as before.

0.3.0:
- `AnyTransaction` is now `Transaction` (130 files: the migrations and the services). No file already imported another `Transaction`.
  The database-and-models skill uses the new names.
- `laravel::db::sqlx` is gone: `db::sqlx::Error` became `db::DatabaseError` (`as_server_error()`, `code: Option<String>`) in
  `src/services/crm_conflicts/mod.rs`, and `sqlx::AssertSqlSafe` became `db::AssertSqlSafe` in `tests/finance_reason_migration.rs`.
- Not in the upgrade notes: `Encrypter::decrypt_string_with_key` (public in 0.2.0) moved to a framework-internal trait that is not
  exported. `src/console/sealed_keys.rs` (key rotation of the conflict-record party documents) now builds a second `Encrypter` with
  only the current key and treats a value it cannot decrypt as encrypted with a previous key.
- Not in the upgrade notes: `Redirect::back()` ignores a `Referer` from another origin (open-redirect hardening) and falls back to the
  session's previous URL or the request origin. No production handler changes: browsers send a same-origin Referer. In
  `tests/crm_dedupe.rs` and `tests/site_identity.rs` the requests that set a custom `Host` now set the Referer on that host (`.from(...)`
  resolves against the Host header present when it is called, so `.header("Host", ..)` must come first).
- CSRF failures return **403** with the `TokenMismatch` error and the header `X-CSRF-Error: token-mismatch` instead of 419.
  The secure-upload guard (`src/http/middleware/mod.rs`) now returns `TokenMismatch` too, so both guards answer the same way.
  `tests/vault.rs` and `tests/site_theme.rs` assert the 403 and the header.
- Frontend: the Inertia error page only receives `{status, message}` from the framework (the middleware `share()` hook does not see
  the error), so a server-side marker prop is not possible. `resources/js/lib/error-message.js` matches the exact framework message
  `CSRF token mismatch.` on a 403 and shows the pt-BR session-expired text (the 419 text). Any other 403 keeps the server message, and a
  419 keeps its text. `tests/error-message.test.mjs` covers the three cases. No Rust test asserts the response body, so keep
  `CSRF_MISMATCH_MESSAGE` in sync with the framework message on every bump.

### Behaviour changes reviewed

| Change | Result |
| --- | --- |
| 0.2.0 sticky connections default to `true` | No read replicas are configured, so no impact. |
| 0.2.0 `LimitBody` JSON key budget (10x the body limit) | The three webhook routes in `src/routes/webhooks.rs` use `LimitBody::bytes(256 * 1024)`, so the budget is 2.5 MB of cumulative key bytes. Real provider payloads are shallow objects of a few KB. Largest realistic payload still fits by two orders of magnitude. |
| 0.2.0 zero `Decimal` keeps its scale (`0.00`) | The app stores money as integer cents and no `Decimal`, `DECIMAL` or `NUMERIC` type appears in `src`, `database` or `tests`. No impact. |
| 0.2.0 database queue `jobs` index `(queue, id)` | Optional migration, only for the database queue driver. Production uses SQS, so **not needed**. |
| 0.3.0 PostgreSQL type-aware statement cache | Run-time failure for untyped string/JSON/Ulid/Vector binds. Raw SQL audited, see below. |
| 0.3.0 JSON 404/405 for unknown `/api/*` routes | `src/routes/api.rs` only has `GET /version`; unknown `/api/*` URIs now answer `{"message":"Not Found"}` without a session. No client depends on the old HTML 404. |
| 0.3.0 fallbacks only for GET/HEAD | The web fallback (`src/routes/web.rs`) is `abort(404)` without the CSRF workaround, so a POST to an unknown URL now gets a plain 404 instead of a CSRF failure. No workaround existed to remove. |
| 0.3.0 75 s idle connection timeout | See `docs/deploy.md`, "Load balancer / idle timeout". |

### Raw SQL audit

0.3.0 caches PostgreSQL statements by SQL text and parameter types. Rust integers, booleans, dates and timestamps send their type.
Strings, JSON, `Ulid` and `Vector` let PostgreSQL infer it, which fails at run time where the SQL gives no type hint. All raw
statements with positional binds in `src` and `database/migrations` were reviewed (`$N` inside `concat`, `||`, `IS NULL`, `CASE`,
`SELECT $N`, function arguments, `ANY($N)`, `LIKE`, and parameters used twice). The test suite found the two statements that failed
(`inconsistent types deduced for parameter $9`: the same string bind was used for a `VARCHAR` column and in `$9 = 'rascunho'`), both in
`src/services/ged.rs` (`upload_new_version` and `restore_version`). Casts added: `$9::text` in both uses in those two
statements, and, preventively, `$2::text, $3::text` in `channel_capture/mod.rs` (hourly cap), `$4::text` in `client_funds.rs` (receipt
reversal) and `$4::text` in `invoicing.rs` (two expense items), all string binds in an `INSERT ... SELECT` list. Every other statement has a
column, a function signature or an existing cast as hint. `db::query!` with `{var}` needs no change.

### Bundled documentation diff review (0.1.4 to 0.3.0)

`docs/documentation.md` itself gained one index entry, "Upgrading" (it links `upgrading.md`, while the file is `upgrade.md`). The
per-topic guides also changed (for example `deployment.md` adds the idle timeout and rewords trusting proxies). The changes
that affect Actaz are the ones listed above. `docs/encryption.md` is unchanged since 0.1.4.

### Encryption AAD (input for #223)

The 0.3.0 framework encryption (`laravel-rust-core-0.3.0/src/crypt/mod.rs`) has **no AAD / associated-data support**. AES-GCM encrypts
and decrypts with an empty AAD (`encrypt_inout_detached(&nonce, b"", ...)`), the payload carries only `iv`, `value`, `mac` and `tag`, and there is
no API to bind a ciphertext to a row (firm, table, column). Binding must be built in the application (for example, a keyed HMAC over
firm and row id stored beside the ciphertext, or wrapping the plaintext with the context and checking it after decryption).

## Consequences

- `laravel::db::sqlx` and the `sqlx` types are gone from the app code.
- Production must keep any load balancer idle timeout below 75 seconds.
- Every future `laravel-rust` bump repeats this review (AGENTS.md section 2) and re-checks the undocumented items above
  (the removed `decrypt_string_with_key`, `Redirect::back()` Referer handling, JSON number serialization).
