# ADR 0047: Firm-scoped encrypted document Vault

- **Status:** Accepted
- **Date:** 2026-12-05
- **Issue:** #59
- **Supersedes:** the filing-proof disk choice in [ADR 0015](0015-filing-proofs-and-segregation.md)

## Context

Legal documents need private, tenant-scoped storage with access audit, safe links to cases and clients, and support for
the existing case confidentiality rules. Filing proofs (#29) already use a private disk but need production storage,
application encryption, and a resumable move into a shared document facility. Case-expense receipts in ADR 0041 provide
the established AES-256-GCM per-file encryption pattern.

## Decision

1. **Dedicated private disk.** `vault` is an unmounted, private disk with local development storage at
   `storage/app/private/vault`. On Laravel Cloud, a private bucket registered under `vault` takes precedence through
   `LARAVEL_CLOUD_DISK_CONFIG`. For an S3-compatible provider, set `VAULT_STORAGE_DRIVER=s3`, `VAULT_S3_BUCKET`, and
   the usual AWS endpoint, Region, credentials, and path-style settings. No object URL is returned; all downloads pass
   through an authorized handler.
2. **Encryption before storage.** Every file is encrypted before `put` with AES-256-GCM under a fresh random data key.
   The compact binary envelope is `ACTAZVLT`, format version 1, a 12-byte nonce, and ciphertext/tag; database fields
   use a versioned Base64 envelope. GCM associated data binds firm id, immutable document id, format version, and the
   field purpose (`title`, `content`, or `wrapped-key`), preventing cross-row, cross-firm, and cross-purpose swaps.
   The data key is wrapped with a domain-separated key derived from `APP_KEY`; `sealed:rotate-keys` re-wraps it and
   accepts `APP_PREVIOUS_KEYS`. The database stores the plaintext byte count and SHA-256 for verification, not file
   contents. Uploads are limited to 10 MiB and accepted MIME types are sniffed from PDF, JPEG, or PNG signatures.
   Filing proofs retain their existing 5 MiB limit. These two multipart endpoints parse a bounded request body in
   memory, avoiding framework temporary files containing plaintext.
3. **Metadata and retention.** Each document stores firm, encrypted title, kind, optional legal-case/contact ids,
   uploader id, disk/path, MIME, plaintext size, SHA-256, and timestamps. User filenames are never persisted. User
   removal sets `deleted_at`; it hides the record from normal lists and downloads while retaining both row and object.
   Filing proofs, receipts, and any document marked with a retention obligation cannot be removed this way. Case-linked
   Vault documents become eligible for erasure through the existing case erasure request after the case's five-year
   retention period ends. That workflow finishes pending legacy-source cleanup, then marks linked filing proofs erased
   and destroys wrapped keys and personal metadata in the same retention transaction. It unlinks the object and attempts
   deletion after commit. Pending cleanup or an in-flight migration/reseal keeps the Vault link intact for a retry.
   Erased proofs remain as tombstones: readers return a pt-BR `410 Documento eliminado` response, migration skips them,
   and key rotation excludes erased Vault rows. The daily orphan sweep removes any object left behind by a storage
   outage. Id-only access logs remain append-only. No file is erased before the existing retention decision permits it.
4. **Authorization and confidentiality.** `law.vault.view` and `law.vault.manage` use the existing profile-permission
   system. Related case ids must resolve through `LegalCase::find_visible` and `LegalCasePolicy`; hidden or cross-firm
   ids return 404 on direct actions. For strict-secrecy cases, documents outside the allow-list are filtered in SQL
   before ordering and the 100-row limit: they do not appear as masked rows, affect visible counts, or emit view events.
   A direct download or removal of an inaccessible item returns 404. Contact links are checked against the active
   firm's `ContactPolicy`.
5. **Access log.** `vault_access_logs` is append-only and stores only firm, document, and user ids, one of `view`,
   `download`, `upload`, or `delete`, and a timestamp. It has no content, title, filename, case number, or request data.
   A composite foreign key keeps the log's firm id aligned with its document. Database triggers reject updates,
   deletes, and truncation.
6. **Filing proofs.** New proof bytes are encrypted before storage. Then the proof row, linked Vault document, and
   upload event commit in one database transaction. A crash between object write and transaction leaves only an
   encrypted orphan; `vault:sweep-orphans` removes unreferenced objects older than 24 hours. The legacy migration
   locks each proof row, verifies the source hash and size, writes and verifies the encrypted target, and persists its
   link plus a pending source-cleanup path before deleting the source. A retry completes that cleanup; duplicate links
   do not stop the batch. `FilingProof::contents` remains backward compatible until every old proof moves. Sealed-case
   protocol numbers and return reasons remain encrypted and continue to follow case sealing. Vault file ciphertext
   does not change when a case is sealed or unsealed.
7. **Key rotation.** `sealed:rotate-keys` re-wraps each Vault data key after `APP_KEY` rotation. File ciphertext is
   unchanged, erased rows are excluded, and old keys in `APP_PREVIOUS_KEYS` allow rotation to resume safely.

## Consequences

- Laravel Cloud buckets and compatible S3 providers receive ciphertext only. Backups must include the Vault bucket or
  the local `storage/app/private/vault` directory and the application key material needed to unwrap file keys.
- Uploads and downloads buffer up to 10 MiB of plaintext in application memory. A larger GED limit would need
  streaming authenticated encryption.
- Filing proofs remain non-deletable through the Vault because deadline evidence is retained; their proof workflow
  remains the source of their review and lifecycle state.
- Case-expense receipts keep the dedicated encrypted disk and retention service from ADR 0041. They can be linked to
  Vault in a later migration without changing this file-encryption format.
