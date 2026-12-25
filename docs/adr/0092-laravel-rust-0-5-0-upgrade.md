# ADR 0092: laravel-rust 0.5.0 upgrade

- **Status:** Accepted
- **Date:** 2026-12-25
- **Issue:** [#505](https://github.com/luisfelipeluis49/actaz/issues/505)
- **Related:** [ADR 0002](0002-stack-and-pinned-laravel-rust.md) (pinned version), [ADR 0074](0074-laravel-rust-0-3-0-upgrade.md) (the upgrade before)

> **Deploy this version only together with [#491](https://github.com/luisfelipeluis49/actaz/issues/491) (ADR 0093).** From this version on, ActaZ offers a post-quantum key exchange to every server it calls, and only #491 has the switch that turns it off for old government servers.

## Context

The project was pinned to `laravel-rust =0.3.0`. 0.4.0 came out on 2026-12-16 and 0.5.0 on 2026-12-22. Both have breaking changes. The upgrade is one PR with one commit per version.

## Decision

Pin `laravel-rust = "=0.5.0"`.

### Changes in our code

0.4.0:

- **Choice rules.** `one_of("a", "b")` in `#[validate]` is now `one_of(["a", "b"])`: 54 rules in 30 files, changed by a script. The rules check the same values as before.
- **Upload limits. Not in the upgrade notes** (one line in the changelog). `LimitUploads` now counts only for forms that the framework reads itself. For any other reader, `LimitBody` counts for the whole form, and its default is 2 MB. ActaZ reads legal documents with its own parser (`secure_upload`), so that their text never reaches a temporary file. Without a change, every document above 2 MB gets a 413. The 13 upload routes now use `limit_secure_upload(<MB>)` (`src/http/middleware/mod.rs`), which sets both limits to the same value. **A new route that uses `secure_upload` must use it too.** A test in `tests/vault/uploads.rs` stores a 3 MB document.

0.5.0: only the pin. No code uses the new `Option` of `queue::dispatch`, `retry_on_lost_connection` or a full `App { .. }` literal.

### Behaviour changes reviewed

| Change | Result |
| --- | --- |
| 0.4.0: TLS moves from `ring` to `aws-lc-rs`, post-quantum key exchange first. **Not in the upgrade notes.** | Changes every outgoing connection that uses the default of the process. See "TLS" below. |
| 0.4.0: "remember me" cookies carry an expiry date | Cookies from before stop working: whoever used "remember me" signs in once more after the deploy. The rules of ADR 0062 (#472, #476) do not change. |
| 0.4.0: `SERVER_BODY_TIMEOUT`, 60 s for each 16 KB of a request body, then 408. **Not in the upgrade notes.** | An upload may be as slow as about 270 bytes per second, so the default stays. See `docs/deploy.md`. |
| 0.4.0: `queue:clear` asks for confirmation in production | No script uses it. |
| 0.4.0: scoped route bindings need a relationship | No route uses `{child:key}` or `scope_bindings`. |
| 0.4.0: ULIDs in lower case | No column holds one. The one use, a file name, was already in lower case. |
| 0.4.0: routes match by method first; `HEAD` reaches the `GET` route | No impact found. |
| 0.4.0: the budget for JSON keys also counts objects and arrays | The webhook routes have a budget of 2.5 MB. Real messages have a few KB. |
| 0.5.0: a query is repeated once after a lost connection, **also a write** | See "Repeated writes" below. |
| 0.5.0: guest limits count an IPv6 `/64` network as one address | Applies to the `Throttle` routes for guests. Our own keys (login lockout, two webhook limits, portal) still use the full address. See "Open points". |
| 0.5.0: `APP_LOCALE` and translations | Not used. The default is `en` as before, and our messages are written in the code. |
| The items of ADR 0074 | The CSRF message is still `CSRF token mismatch.`. `Encrypter` and the handling of `Referer` in `Redirect::back()` did not change for us. |

### Repeated writes

When a connection is lost during a query outside a transaction, 0.5.0 opens a new one and sends the query again. If the database had already stored the first one, a write happens twice. There is no setting to turn this off. Inside a transaction nothing is repeated. We looked at the writes outside transactions:

- **Money, invoices, NFS-e, payment providers, court filing, signatures:** new rows are inserted in a transaction. Later steps
  run in one too, or change a row only when its status and `revision` still match; the second try then changes nothing and the
  step ends with a conflict (409) or is found by the job that recovers stale rows. With 0.3.0 the same moment gave an error and left the
  same row. A request to an outside system is never part of the repeated query.
- **Incoming webhooks, WhatsApp messages, e-mails with a `dedupe_key`:** a unique key with `ON CONFLICT DO NOTHING`.
- **Counters of attempts:** may count one more, which only makes a limit stricter.
- **Outgoing webhooks of a firm** (`outbound_webhook_deliveries`) have no unique key: the receiver could get one event twice, with the
  same `delivery_id`, by which it can drop the second.
- **Queued jobs** (`QUEUE_CONNECTION=database`): a push is a plain insert, so one job can be in the queue twice. Jobs that work on a list (e-mails, webhooks) claim each row, and an agent run is claimed once, so the second finds nothing to do. Transcribing a Vault document only looked for a stored transcript, so two workers could pay for two AI calls. It now holds a lock per document, and the second job waits for the first (`transcribe_vault_document_once`, with a test). The lock needs a cache store that all workers share (`CACHE_STORE=database`). Two jobs still have the small risk of a second paid call, but not of a second result: checking a document requirement (`document_validation.run`) and indexing a source (its embeddings).
- **What else can be doubled:** a line in a log (`activity_log`, certificate use) and a plain record that a person creates in a form, such as a task or a hearing. Before, the person saw an error page and usually sent the form again, with the same result.

**A repeat that looks already done.** A unique key or a status check stops the double, but the repeated query then answers "nothing changed", as if somebody else had done the work:

- An agent run (`agent_runtime/runner/lifecycle.rs`, `persist_run_start`) stays `running` without a worker until `agent_runtime.sweep_stalled` marks it as failed. The person can start it again.
- A scheduled report (`reports/schedules/delivery.rs`) is not sent that day. The log now has a warning. It also appears when somebody changes a schedule that already ran that day.
- A cache lock or a scheduled command `without_overlapping` can look taken until its time is over. That run is left out; the next one works.

**Rule for new code:** a write that must not happen twice belongs in `db::transaction` or needs a unique key, and a claim that finds nothing says so.

### Raw SQL audit

ADR 0074 describes the risk: PostgreSQL must be able to tell the type of every `$N`. The code that binds values and caches statements did not change between 0.3.0 and 0.5.0 (`postgres.rs` changed only in how it opens and closes connections), so the upgrade adds no new case. We also let PostgreSQL prepare all 1,045 statements with binds, without telling it any type. It refuses seven:

- Two updates of `vault_documents` use a bind only as the result of a `CASE` (`services/ged/custody.rs`, legal hold; `services/ged/transition.rs`, end of retention). They work because laravel-rust sends the type of each value, and the tests of `ged_lifecycle` run both.
- Five are in the migration `2026_12_05_000482`, which reads columns that it drops itself.

### TLS

With this version the framework installs `aws-lc-rs` as the TLS library of the process and offers the post-quantum key exchange X25519MLKEM768 first, then the classical ones. Its first message to a server is larger, and some old servers or firewalls may not accept that. `ring` is still in `Cargo.lock` until [#491](https://github.com/luisfelipeluis49/actaz/issues/491), which also adds the switch back to the classical key exchange. **Deploy both together.**

### Encryption with associated data (#254)

**0.5.0 does not support it.** `laravel-rust-core` still calls AES-GCM with empty associated data, and the folder `src/crypt` is the same in 0.3.0 and 0.5.0. Binding a value to its firm and column has to be built in ActaZ, as #254 plans.

### Bundled documentation diff

`docs/documentation.md` gained two entries, "Localization" and "AI SDK". Of the pages behind it, the ones that matter here are `deployment.md` (`SERVER_BODY_TIMEOUT`), `queues.md` (unique jobs), `database.md` (repeated queries, transaction observers) and `rate-limiting.md` (IPv6 networks).

## Consequences

- People with "remember me" sign in once more after the deploy.
- Every bump repeats this review. The changelog must be read in full, not only the upgrade notes: the upload limit and the TLS library were only there or nowhere.

## Open points

- Our own limit keys use `request.ip()`. A visitor with an IPv6 network can change the address to get around them. `request.ip_network()` would close that. Not part of this upgrade.
- New features that may replace own code later: unique jobs, `auth.attempt(..).throttle(..)`, `first_or_fail`.
