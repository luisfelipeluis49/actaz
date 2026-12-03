# ADR 0013: Publication sources, DJEN rate limiting, idempotent storage and revisions

- **Status:** Accepted
- **Date:** 2026-12-03
- **Issue:** #27 (spike 0007 drafts 1 and 2)

## Context

Since 16/05/2025, procedural deadlines for lawyers' intimations run from the DJEN (Res. CNJ 455/2022 Art. 11 §3º). Spike 0007 found a public, unauthenticated DJEN API (`comunicaapi.pje.jus.br`, OpenAPI `djen.yml` v1.0.4) with the following constraints:

- it can be queried by (OAB number, state) or by CNJ number;
- pages hold 5 or 100 items, and OAB and CNJ searches are capped at 10,000 results;
- the rate limit is per IP, about 20 requests per window, with `x-ratelimit-remaining` headers;
- the spec advises: "Ao receber um erro 429 orienta-se aguardar 1 minuto";
- using several IPs to get around the limit "é considerado uso abusivo".

Items have a stable numeric `id`, and their content can change later, for example when an item is cancelled. The API terms of use are still under legal review (#81).

## Decision

1. **Source abstraction.**
   - `PublicationSource` (`src/services/publications/`) has `key()` and `fetch(&SourceQuery) -> Result<Fetched, SourceError>`. `SourceQuery` is `ByOab { number, state, from, to }` or `ByCaseNumber { digits, from, to }`.
   - There are two implementations: `DjenPublicationSource` (HTTP through `laravel::http::client`, which pages through results at 100) and `FakePublicationSource` (in memory, for tests and development).
   - Sources never touch the database. The import pipeline (`services/publications/import.rs`) takes a `&dyn PublicationSource`, so other sources (an aggregator, STF) can be added later behind the same trait.
2. **One process-wide rate limiter.**
   - `RateLimiter` serialises DJEN requests: one request at a time, and the permit is held for the whole request.
   - It pauses 60 s after a 429, or when `x-ratelimit-remaining` reaches 0. The window length is undocumented, so 60 s is used for both.
   - A 429 is retried up to 3 times per page. The client's own `.retry()` is not used.
   - Time comes from an injectable `Clock`; tests use `FakeClock`, so no test ever sleeps.
   - Production uses the single `DJEN_LIMITER` static. "Process-wide" assumes one queue worker runs the import: the job is scheduled with `on_one_runner` and `without_overlapping`, and there is no proxy or IP rotation.
   - `without_overlapping` on a scheduled `.job()` only locks the dispatch, not the worker's run. The single-run guarantee comes from one dispatch per day (gated to the 03:00 local hour) and the job's 3-hour timeout with `tries = 1`.
   - If ActaZ ever runs several workers that may import at the same time, the limiter must move to a shared store (cache locks), or the work must move to the caderno strategy (spike draft 3).
3. **Per-firm storage, keyed idempotently.**
   - Each firm stores its own row per `(firm_id, source, source_id)` (unique index), so AGENTS.md rule 1 holds without a global raw table.
   - Only items matching the firm's CNJ numbers or OAB pairs are stored (LGPD minimisation).
4. **Revisions.**
   - `content_sha256` hashes a canonical content subset: text, active and status flags, cancellation fields, dates, and recipients sorted. Bookkeeping fields such as recipients' `updated_at` don't create spurious revisions.
   - When the hash changes, the previous payload is saved in the append-only `publication_revisions` before the row is updated.
   - Cancellation is detected from `ativo`, `data_cancelamento` and `motivo_cancelamento`. The fatal dates of derived deadlines are never touched (#91).
5. **Audit.** Every query writes a `publication_import_runs` row, on success, with zero results or on failure. It records the redacted query key, the range, the HTTP status, the request count and the item counts.
6. **No leaks.**
   - DJEN client errors are never propagated with `?`, because the framework's error report includes the URL and the start of the body.
   - They are mapped to `SourceError`, which holds only the query kind, the status and a fixed reason.
7. **Publication date.** It is computed by the #24 engine, never by hand, and stored with the rule version.
8. **Off by default.** `DJEN_IMPORT_ENABLED` defaults to false until #81 clears the API terms. *Superseded by ADR 0016 decision 4 (#107): on by default under the F1 limits.*

## Consequences

- Tests use recorded, anonymised fixtures (`tests/fixtures/djen`) through `client::fake().prevent_stray_requests()` or the fake source. CI never calls DJEN.
- A firm with N OAB pairs costs N requests per day, plus one per active case on Mondays. At about 20 requests per minute, this suits firm-scale volumes. Hundreds of firms would need the caderno reconciliation or a CNJ agreement.
- The same communication can be stored once per firm. That duplication is accepted in exchange for strict tenant isolation.
- Sealed cases (#28): matching uses the blind index (`LegalCase::cnj_condition`), and a publication linked to a sealed case is stored encrypted (ADR 0014, decision 6).
