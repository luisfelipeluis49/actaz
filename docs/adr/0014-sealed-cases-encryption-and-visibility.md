# ADR 0014: Sealed cases: visibility helper, encryption at rest and court credentials

- **Status:** Accepted; amended by ADR 0017 (strict secrecy per case and the sealed-case view log, #99)
- **Date:** 2026-12-03
- **Issue:** #28 (`needs-legal-review`, `lgpd`)

## Context

AGENTS.md rule 3: sealed-case data (Art. 189 CPC) and court credentials must be encrypted at rest and never logged,
sent to LLMs or shown in errors. LGPD Art. 46 requires technical measures against unauthorised access "desde a fase de
concepção". Before #28, `legal_cases.is_sealed` existed but did nothing, and every member with `law.cases.view` saw
every case. #27 (publications) needs to find cases by CNJ number, and #27 and #30 add new case-linked queries in
parallel. Behaviour and legal text: `docs/domain/sealed-cases.md`.

## Decision

1. **Allow-list visibility, one helper.** `case_members (firm_id, legal_case_id, user_id, added_by_id)` lists who may
   see a sealed case. All case visibility goes through `LegalCase::visible_to / visible_ids / find_visible /
   can_view_id / can_view` in `src/models/legal_case.rs`. Anything the user can't see is a 404, never a 403, so a
   sealed case's existence is not revealed. Active holders of `law.cases.sealed.manage` (the partners) see every
   sealed case of their firm (product owner decision, 2026-12-03: the partners supervise every case and
   professional secrecy is shared inside the firm; see `docs/domain/sealed-cases.md`).
2. **Shadow storage instead of changing column types.** The real text of a sealed case (title, CNJ number, subject,
   opposing party, description) is one `Encrypted<CaseText>` JSON value in `legal_cases.sealed_text`. The plain
   columns keep their types and hold a neutral placeholder (`"Processo sigiloso"`) and `NULL`s. Reasons:
   - existing and parallel code that reads `case.title` keeps compiling, and if it forgets the helper it shows the
     placeholder, not plaintext or ciphertext (fail closed);
   - `LegalCase::text()` is the single reader; `Encrypted` redacts `Debug` and refuses to `Serialize`.
   Alternatives rejected: per-field `Encrypted<String>` columns replacing `title` etc. (breaks typed queries, ordering
   and every reader); separate `sealed_cases` table (a second source of truth for the same case).
3. **Framework encryption.** `laravel::crypt::Encrypted` with `APP_KEY` (AES-256-CBC + HMAC-SHA256 by default). No
   custom ciphers. Court credentials store `login`, `password` and `notes` the same way.
4. **Blind index for CNJ lookups.** `case_number_index = HMAC-SHA256(K_idx, firm_id || canonical CNJ)`, hex, where
   `K_idx = HMAC-SHA256(APP_KEY, "actaz.legal-cases.cnj-index.v1")`. It is set for every numbered case, so #27 can use
   `LegalCase::cnj_condition` (plain column or index) without caring whether the case is sealed. The firm is part of
   the message so the same number in two firms doesn't correlate. laravel-rust 0.1.4 keeps its HMAC helper
   crate-private, so `src/support/blind_index.rs` uses the same `hmac`/`sha2` crates (pinned to the versions already
   in `Cargo.lock`). HMAC is a standard construction from an audited crate, not hand-rolled crypto. The index reveals
   equality of numbers within a firm, which the firm already knows.
5. **Credentials are revealed, not rendered.** Only `POST /erp/juridico/cofre/{id}/revelacao` returns a credential's
   values, as JSON with `Cache-Control: no-store`, after the `current_password` rule passes. laravel-rust 0.1.4 has no
   "password confirmed recently" middleware (checked the bundled `authentication.md`, `validation.md`,
   `middleware.md`), so each reveal asks for the password. Reveals are throttled (10/min) and logged without values.
6. **Publications follow their case.** A publication linked to a sealed case keeps its text, payload and CNJ number
   only in `publications.sealed_content` (and revisions in `sealed_payload`), with empty placeholders in the plain
   columns, the same shadow-storage pattern as decision 2. Sealing and unsealing a case rewrite its publications.
7. **Never leak by construction.** Activity metadata holds field names and ids only; `dont_flash` keeps sealed text
   and credential fields out of the session's old input; LLM services are fenced off by a structural test.

## Key handling and rotation

- `APP_KEY` is the only secret. It encrypts `sealed_text` and credentials and derives the blind-index key. Keep it
  out of the repository (AGENTS.md rule 7) and in the deployment's secret store.
- To rotate: move the current key to `APP_PREVIOUS_KEYS`, generate a new `APP_KEY`, deploy, then run
  `laravel sealed:rotate-keys` (`src/console/sealed_keys.rs`). It re-encrypts every value that a previous key opens and
  recomputes the blind indexes with the new key. It writes only ciphertext and indexes, so it does not count as an edit
  of a case. Remove the old key only after it ends with exit code 0.
- A value that no key opens does not stop the command (#519). The value and everything computed from it stay as they
  are, the other columns, rows and tables go on, and the command ends with exit code 1 and a list of tables, counts and
  record IDs, without content. A second run is safe. For this, the rotation reads columns as plain strings and opens
  them through `support::key_rotation`: reading an `Encrypted<T>` that cannot be opened fails for the whole query. New
  encrypted columns go through the same helpers, and their model uses `LenientEncrypted<T>` (below).
- The same list has what else the command could not finish (#519): a case text that opens but has no known form (it is
  encrypted again, its index stays), a WhatsApp thread whose new hash another thread already has, and files of filing
  proofs that are still outside the Vault. The list is printed also when a later stage fails.
- `--accept-lost <table>:<id>` is for a value that is lost for good. It is written to the activity log
  (`keys.loss_accepted`), and that record no longer counts for the exit code. `firm_security_policies` keeps how many
  values the last complete run left out (`last_key_rotation_skipped`); with any, the page of the security posture shows
  the rotation as incomplete. What to do in each case: [deploy.md](../deploy.md#change-of-app_key).
- Between the deploy and the command, CNJ lookups of sealed cases miss (the old index no longer matches); decryption
  keeps working through `APP_PREVIOUS_KEYS`.
- The same command rewraps CRM triage fields, encrypted consent evidence (IP and user-agent), and interaction
  summaries. This changes ciphertext only and preserves plaintext evidence. For consent evidence and interaction
  summaries, the command holds an exclusive table lock and restores the append-only trigger within the transaction.
  Run the command with the table owner's privileges during a maintenance window. See
  [ADR 0021](0021-crm-intake-and-consent.md) and [ADR 0022](0022-crm-interaction-logs.md).
- A page does not fail because of one such value (#519). Encrypted columns have the type
  `support::lenient_encrypted::LenientEncrypted<T>`: it keeps a value that no key opens as it is stored, and `read`
  makes the caller decide. A page shows a fixed text. That text is never
  stored, and saving a form without a new value keeps the ciphertext. An act that needs the value (a filing, a deadline
  that takes its court from the number, monitoring, lifting the secrecy) is refused. The case stays sealed, with the
  same visibility and the same CNJ index. Its publications are not searched for by number, and the people who may see
  it are told so. Two contacts are not merged when that would delete a text beside an unreadable one. The log names table and ID once per record and process, without content.
  What leaves the firm never carries the fixed text: the client portal, printed documents and invoices say that the
  text is unavailable or leave it out, and an export says that the value is stored and could not be read. A list, a
  total or a check keeps the record and says what it could not read. A job that goes through many records passes over
  the one value and goes on with the others. A secret that no key opens (token, password, provider key) counts as not
  configured, and its page names the reason. The fixed text typed into a form is refused at its field.
  The terms of a proposal are refused as a whole, with a message: an offer with a part missing is worse than none.
  Three places stay with `Encrypted<T>`, because an error is the safe answer there or nothing reads them in a list:
  the two-factor secrets, the NFS-e records and the inquiries of the marketing website.
- Changing `APP_CIPHER` makes existing ciphertext unreadable even with old keys; don't.

## Consequences

- Case-linked queries must use the helper (#27 and #30 were wired to it at integration); `deadlines::firm_cases` and
  `find_firm_case` now take the user, so stale call sites fail to compile instead of leaking.
- A sealed case's text is not searchable except by exact CNJ number and client name.
- Plain metadata (court, comarca, status, dates, client, responsible lawyer) stays unencrypted; see the TODO(legal)
  list in `docs/domain/sealed-cases.md`.
- Two writes on update (fields, then text) are not in one transaction; a failure between them leaves the previous
  text, which is safe.
