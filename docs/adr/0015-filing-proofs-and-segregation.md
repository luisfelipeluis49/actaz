# ADR 0015: Filing proofs on a private disk, and segregation of duties in the deadline workflow

- **Status:** Accepted
- **Date:** 2026-12-03
- **Issue:** #29

## Context

#29 replaces one-click deadline completion with a workflow (triage → assigned → in progress → filed → completed) in
which the filer uploads a court receipt and a second user checks it. This is the first feature that stores user files.
The files are legal documents of the firm's clients, sometimes of sealed cases (Art. 189 CPC, ADR 0014), so they must
never be publicly reachable, and a sealed case's files must be encrypted at rest (AGENTS.md rule 3). The domain rules
are in `docs/domain/deadline-workflow.md`.

## Decision

1. **Framework storage, dedicated private disk.** `laravel::storage` (0.1.4) with a disk named `filing_proofs`
   registered in `src/config/filesystems.rs` as `LocalDisk::new("storage/app/filing-proofs")` **without** `.mount()`,
   so no URL (public or temporary) can serve it. The built-in `local` disk was not used because it is mounted for
   signed temporary URLs and is the default disk other features may write to. Every proof row stores its `disk` name,
   so a later migration to another disk is possible per row.
2. **Production:** Laravel Cloud container disks are wiped on every deploy and not shared between instances. Attach a
   **private** Object Storage bucket named `filing_proofs`; the config keeps a Cloud bucket with that name instead of
   the local fallback. No code change.
3. **Paths and names.** `firms/{firm_id}/deadlines/{deadline_id}/{ulid}.{ext}`; the extension comes from the content
   (`UploadedFile::extension`), never from the client filename, which is neither used nor stored (data minimisation,
   and a filename can reveal a sealed case). Downloads use a neutral name.
4. **Validation by content.** `mimes("application/pdf", "image/jpeg", "image/png")` and `max_kilobytes(5120)`: the
   framework sniffs magic bytes. 5 MB stays well under the 16 MB multipart limit, so oversized files get the pt-BR
   validation message rather than a 413. The model re-checks the sniffed type before storing.
5. **Encryption for sealed cases.** `laravel::crypt` only encrypts strings, so the bytes are hex-encoded and then
   `crypt::encrypt_string` (AES-256-CBC + HMAC with `APP_KEY`). Hex was chosen over base64 to avoid a new dependency
   (`hex` is already used by the blind index); it costs about 2.7× the file size, acceptable for 5 MB receipts. The
   protocol number and any return reason are encrypted the same way. SHA-256 is computed on the plaintext so the
   integrity value is comparable across sealed and unsealed proofs. Proofs follow their case's sealing, as #28 does
   for publications: `LegalCase::write_text` calls `FilingProof::reseal_for_case`, which rewrites each proof
   encrypted (or plain on unsealing) under a new name, updates the row, then deletes the old file. Key rotation: `APP_PREVIOUS_KEYS` keeps old files
   readable; a re-encryption job is a follow-up if keys are ever rotated (`TODO`).
6. **Downloads through a handler.** `GET /erp/juridico/prazos/{id}/comprovantes/{proof_id}` loads the deadline through
   the sealed-case visibility helper, then the proof scoped to that deadline and firm (404 otherwise), authorises with
   `FilingProofPolicy::view`, decrypts if needed, and returns a `Download` (`Content-Disposition: attachment`) with
   `X-Content-Type-Options: nosniff` and `Cache-Control: private, no-store`.
7. **Segregation of duties in the server.** Approving or returning a filing requires `law.deadlines.double_check` and
   that the reviewer is not the uploader of the current proof. The rule lives in `models::deadline_workflow` and has
   no profile bypass (the Administrator, who holds every permission, can't check their own filing). The UI only
   mirrors it.
8. **State machine as a pure function.** `WorkflowStatus::after(action)` is the single transition table, unit tested
   for every status × action pair; the async operations call it first and turn a refusal into a pt-BR validation
   error. `deadlines.workflow_status` is nullable (merge safety with parallel branches and factories) and read through
   `Deadline::workflow()`.
9. **Audit.** Every transition logs ids and states only (`from`, `to`, proof id). Protocol numbers, reasons and file
   data never go to `activity_log`.

## Consequences

- Files exist outside the database: backups must include the bucket (or `storage/app/filing-proofs` locally).
- Encrypted proofs are read fully into memory to decrypt (limit 20 MiB stored); fine for receipts, not for large
  documents. The GED module (#future) may need streaming encryption.
- There is no deletion of proofs; they are kept as evidence. Retention rules (LGPD) are a follow-up with the GED.
- `completed_at` keeps its meaning (deadline cumprido), so the agenda, the case page and #24's reports are unchanged.
