# Crypto parity: Rust ↔ Go (issue #258, F4b)

Oracle: tag `rust-final`. Go: `go.laravel.com v0.3.0` plus `support/sealed`, `commands/sealed_rotate_keys.go`, `models/activity_log.go`, `listeners/activitylog`. This is the "decrypt spike" of `contract/README.md` open question 2.

## The cipher, and what the deployment must confirm

- **Column encryption is the framework's, unchanged.** Rust `laravel::crypt` (laravel-rust-core 0.3.0) and Go `go.laravel.com/crypt` write the same payload: `base64( {"iv","value","mac","tag"} )`, each field base64, `mac` and `tag` empty strings when unused.
  - `AES-256-CBC` (the default of both, `APP_CIPHER` unset): PKCS7 padding, 16-byte IV, `mac = hex(HMAC-SHA256(key, base64(iv) ‖ base64(value)))`, `tag` empty.
  - `AES-256-GCM` / `AES-128-*`: 12-byte IV, GCM tag in `tag`, `mac` empty, **empty AAD**.
  - `Encrypted<String>` encrypts the raw string; any other `T` encrypts its JSON. Previous keys (`APP_PREVIOUS_KEYS`) are tried after the current one, in order.
- **Proven both ways for CBC and GCM** (golden vectors below). So Go reads every Rust-written column and Rust reads every Go-written one, whichever of the two ciphers production uses.
- **The deployment owner must confirm one value: `APP_CIPHER` of the deployed Rust app**, and that Go runs with the same `APP_CIPHER`, `APP_KEY` and `APP_PREVIOUS_KEYS`. Unset means CBC, which is what the Rust tests pin (`tests/*.rs` use `APP_CIPHER=AES-256-CBC`) and what `.env.example` implies. If production was set to a GCM variant, Go must be set to it too; changing the cipher makes existing ciphertext unreadable even with old keys (ADR 0014). Also confirm the key is 32 bytes: the Vault wrapping key is derived from the raw bytes, and Rust parses previous Vault keys as AES-256 keys.
- `sessions` and encrypted cookies use the same encrypter; capabilities row 15 still plans a forced re-login at cutover.

## Column encryption is not bound to firm or column (by design, today)

The task text asked for AAD binding "as the Rust code does". The Rust code does not bind columns: the framework encrypts with an empty AAD, ADR 0074 and 0076 say so, and `tests/column_encryption_binding.rs` pins it. Binding is issue #254 (open, no ADR, "no re-encryption in M7"). Go therefore uses `go.laravel.com/crypt.Encrypted[T]` as the column type, because any other format would not read Rust's rows. `TestColumnCiphertextIsNotBoundToFirmOrColumn` pins the current behaviour; #254 flips it.

The **Vault envelope does bind** firm, object id and purpose, and `support/sealed` implements it byte for byte (below). Its tamper tests cover AAD mismatch.

Guidance for a model field: `X *crypt.Encrypted[string] \`json:"-" db:"x_encrypted"\``. Always `json:"-"`: `Encrypted` refuses to marshal and prints `Encrypted([redacted])`. Never put `.Value` in a log line, an error, an Inertia prop or an activity-log entry. `support/sealed` errors are sentinels (`ErrDecrypt`, `ErrFormat`, `ErrKey`) and name no value or key.

## Vault envelope (`src/services/vault.rs`)

| Item | Value |
| --- | --- |
| Algorithm | AES-256-GCM, 12-byte random nonce, 16-byte tag |
| Envelope | `ACTAZVLT` ‖ `0x01` ‖ nonce ‖ ciphertext‖tag (raw bytes in storage objects) |
| Database form | `v1:` + standard base64 of the envelope |
| AAD | `actaz-vault\0` ‖ `0x01` ‖ firm_id i64 BE ‖ id i64 BE ‖ len(purpose) u16 BE ‖ purpose; purpose is `title`, `content` or `wrapped-key` |
| Data key | 32 random bytes per document (and per version); encrypts title and content |
| Wrapping | data key sealed under `SHA-256("actaz.vault.app-key.v1\0" ‖ raw APP_KEY bytes)` with purpose `wrapped-key`; previous keys are tried after the current one |
| Version rows | `vault_document_versions.data_key_encrypted` is wrapped with `(firm_id, document_id)`, not the row id |

API: `AssociatedData`, `Seal`/`Open`, `SealFor`/`OpenFor`, `NewDataKey`, `WrapDataKey`/`UnwrapDataKey` (reports `usedPrevious`), `EncodeEnvelope`/`DecodeEnvelope`.

## Blind indexes and unkeyed hashes

`Index(key, label, firmID, value) = hex(HMAC-SHA256(HMAC-SHA256(APP_KEY, label), firmID_i64_BE ‖ value))`, compared with `Equal` (`hmac.Equal`, constant time); `Matches`/`Candidates` look a value up under every key between a rotation and the rotation command.

| Label | Use in Rust |
| --- | --- |
| `actaz.legal-cases.cnj-index.v1` | `legal_cases.case_number_index`, Domicílio communications |
| `actaz.process-movements.raw-hash.v1` | `process_movements` raw digest (never looked up, needs no recompute) |
| `actaz.crm.conflict-document.v1` | `opportunity_opposing_parties.document_index`, `crm_conflict_records.subject_document_index` and `opposing_parties[].document_index` |
| `actaz.crm.conflict-hit.v1`, `actaz.crm.conflict-snapshot.v1` | conflict report hashes |

**`phone_hash` (issue #228) is not keyed at `rust-final`:** `hex(SHA-256("{firm_id}:{phone}"))` (`whatsapp_threads`, `whatsapp_webhook_events`). Go reproduces it as `PhoneHash` for parity and marks it as such; the keyed replacement is #228's work (new versioned label and a recompute command). `contact_consents.text_hash` is `SHA-256(text)` of the public consent text (`TextHash`), not personal data.

The CNJ index takes the canonical masked string (`CnjNumber::to_string()` in Rust); porting `support/cnj` is a later wave.

Other things derived from the key: `case_expense_receipts` encrypt the file with a framework AES-256-GCM encrypter whose key is a per-receipt random string stored in `data_key_encrypted` (itself a framework column); the XSRF cookie prefix (`src/http/middleware/mod.rs`) hashes the key, and belongs to the framework's cookie code. `contacts.tax_document_encrypted` has no index column.

## Golden vectors

- Fixture: `support/sealed/testdata/rust_vectors.json`, written by the Rust oracle (`scripts/migration/crypto-vectors`, a standalone Cargo project on `laravel-rust-core =0.3.0`, with the vault and blind-index functions as frozen oracle copies of `rust-final`, pinned on purpose; **test-only keys**). It holds 16 column payloads (AES-256-CBC and AES-256-GCM, current and previous key, string, JSON text, empty string, serde JSON), 3 vault envelopes, 2 wrapped keys and 15 blind indexes. Go CI decrypts all of them on every run.
- Regenerate: `cd scripts/migration/crypto-vectors && CARGO_TARGET_DIR=<private> cargo run --offline -q -- gen > ../../../support/sealed/testdata/rust_vectors.json`
- Go read-back: `TestGoWrittenVectorsReadBackInGo` builds the Go-written vectors and reads every one back on every `go test`, with no variable or toolchain.
- Go → Rust: `CRYPTO_GO_VECTORS_OUT=$PWD/go_vectors.json go test -tags vectors ./support/sealed -run TestWriteGoVectors` (the writer is behind the `vectors` build tag), then `cargo run --offline -q --manifest-path scripts/migration/crypto-vectors/Cargo.toml -- verify go_vectors.json`.

Result of the run for this PR:

```text
Rust → Go   go test -race ./support/sealed
  PASS TestRustColumnCiphertextsDecryptInGo     (16 payloads, CBC+GCM, current+previous key; UsesPreviousKey correct)
  PASS TestRustJSONColumnsDecodeAsStructsInGo
  PASS TestRustVaultEnvelopesOpenInGo           (AAD bytes identical to Rust)
  PASS TestRustWrappedDataKeysUnwrapInGo        (current and previous APP_KEY)
  PASS TestRustBlindIndexesMatchGo              (5 labels × firms)
  PASS TestRustUnkeyedHashesMatchGo             (phone_hash, text_hash)
Go → Rust   crypto-vectors verify go_vectors.json
  OK: Rust verified 27 Go-written vectors      (12 columns, 3 envelopes, 2 wrapped keys, 10 blind indexes)
```

## Key rotation: `sealed:rotate-keys`

`laravel sealed:rotate-keys [--dry-run] [--batch=100] [--allow-pending]` (`commands/sealed_rotate_keys.go`, registered in `bootstrap.Options.Commands`). `support/sealed.Columns` is the one list of encrypted columns (141 entries); `sealed.Rotate` walks it, one transaction per column:

- Decrypts as a raw string and re-encrypts with the current key only when a previous key was needed, so plaintext bytes never change and Rust can still read rotated rows. `--dry-run` counts and writes nothing: it never lifts a guard or disables a trigger (`TestDryRunLeavesTheAppendOnlyTriggerAlone`). A second run rewrites nothing.
- Modes: `Direct` (plain UPDATE), `Setting` (an immutability trigger honours a transaction-local `actaz.*_rotation` setting, restored afterwards), `Trigger` (the append-only trigger is disabled and re-enabled in the same transaction: `contact_consents`, `contact_interactions`, `conflict_clearances`, `proposals`), `WrappedKey` (Vault data keys, re-wrapped), `Service`.
- Blind indexes recomputed with the column: opposing-party and conflict-record documents.
- **How the list was audited.** Columns named `*_encrypted` come from the schema snapshot (111 minus the `filing_proofs.is_encrypted` flag and the Vault title). Columns without the suffix come from the `Encrypted<` fields of `src/models` and from every `UPDATE` in the Rust rotate functions; that audit found five the first pass missed (`finance_entries.description`, `finance_titles.description`, `invoices.service_description`, `invoice_items.description`, `invoice_items.member_name_snapshot`). They are pinned in `plainNamedEncrypted`, and `TestPlainNamedRegistryColumnsMatchTheRustEncryptedFields` checks every non-suffixed registry column against the `Encrypted<` struct fields of Rust (`scripts/migration/rust-encrypted-fields.py`, output committed as `support/sealed/testdata/rust_encrypted_fields.txt`), with six documented raw-SQL/JSON exceptions. Seeded rows prove that the real immutability triggers accept the rotation UPDATE for `finance_titles`, `finance_entries` and `crm_conflict_records` (with its blind index); the other guarded tables are checked by trigger name or setting, not with data.
- **Every new encrypted column must be added to `Columns`.** `tests/feature/crypto_registry_test.go` fails when a `*_encrypted` column of the migrated schema is neither registered nor in `Excluded`, when a registered column does not exist, and when a mode does not match the database triggers.
- **Pending (`ModeService`): 16 columns** that need their owning service ported first, because they recompute a CNJ index, run inside an erasure transaction, rewrite a sealed case or use a composite key: `legal_cases.{sealed_text,secrecy_lift_decision,portal_status_summary_encrypted}`, `publications.*`, `publication_revisions.sealed_payload`, `domicilio_communications.{source_process,content}`, `domicilio_openings.cpf`, `process_monitors.cnj_number_encrypted`, `crm_conflict_records.opposing_parties` (JSON-embedded), `firms.finance_tax_proceeding_note_encrypted`, `security_incident_events.summary_encrypted`, `client_fund_bank_details`, `finance_contact_documents`. While any is pending a real run prints a warning and **exits non-zero** after rewriting everything else, so a script cannot drop the old key early; `--allow-pending` acknowledges it (a dry run always exits 0). Keep the old key in `APP_PREVIOUS_KEYS` until a service port passes its `sealed.ServiceRotator` to `commands.NewSealedRotateKeys`. Operator output is in English and starts with the effective batch size.
- Services of the Rust app that rotate their own tables in `sealed_keys.rs` are covered by the registry instead of per-service functions; `UPDATE` by primary key `id` (a uuid for `payment_secret_reveals`), scanning every tenant, as Rust's key maintenance does.
- Run it with the table owner's role in a maintenance window (it uses `ALTER TABLE … DISABLE TRIGGER`). Between the key change and the run, blind-index lookups of rotated rows miss; use `Candidates` for lookups in that window.

## Activity log

Same row shape as Rust: `activity_log(id, firm_id, user_id, action, subject_type, subject_id, metadata json, created_at, subject_key)`. `models.RecordActivity` writes one entry (UTC `created_at`); events in `events/activity.go` and listeners in `listeners/activitylog` port `UserLoggedIn`, `UserProfileUpdated`, `ContactCreated` and `ContactInteractionLogged` (the last at dispatch, like `#[listener(at_dispatch)]`). Reads go through `ActivityForFirm` (firm-scoped).

- **No database trigger makes `activity_log` append-only.** The migrated schema (and so Rust) has none: the table, sequence, primary key, two indexes and two foreign keys only. Rust enforces it by never writing an update, and ADR 0019 deletes `court_credential.revealed` rows after five years, `tests/retention.rs` updates `created_at`. A trigger would change the snapshot (`schema_diff.sh`) and block that retention job, so this PR does not add one. Append-only is enforced in Go: the model package offers no update or delete, and `TestNoGoCodeUpdatesOrDeletesActivityLogRows` fails the build if any Go file updates, deletes or truncates the table or calls a `model` write on `ActivityLog` (the retention job gets an allow-list entry with its test). A trigger with a retention GUC is the alternative if the owner wants database enforcement.
- No sensitive payloads: events carry identifiers and enumerations (`TestEventsCarryNoFreeText` fails on a new free-text field), and `RecordActivity` refuses the exact keys `password`, `token`, `secret`, `sealed_*`, `cpf`, `cnpj`, `case_number`, `content`, `plaintext`, at any depth (objects and arrays are scanned). Metadata is a typed struct per action, converted to JSON once. Matching is exact on purpose: Rust logs `vault_document_id`, `document_kind`, `credentials_deleted` and `monthly_token_budget`, and a listener error stops the event. Note that the Rust handlers for appointments and tasks put the `title` in the metadata; that is not a sealed value, but later waves should revisit it.
- Kept for parity, flag for the owner: `auth.login` stores the user's **email** in `metadata`. The email is the sign-in identifier, not a sealed value, but it is personal data in an append-only table; ADR 0019/LGPD erasure must treat it. Tracked in #228: log `user_id` only instead of the email.
