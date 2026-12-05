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
   `data_key_encrypted` wraps that key with the configured application cipher and `APP_KEY`. The database stores the
   plaintext byte count and SHA-256 for verification, not file contents. Titles and wrapped keys are encrypted with
   the application key. Uploads are limited to 10 MiB and accepted MIME types are sniffed from PDF, JPEG, or PNG
   signatures. Filing proofs retain their existing 5 MiB limit.
3. **Metadata and retention.** Each document stores firm, encrypted title, kind, optional legal-case/contact ids,
   uploader id, disk/path, MIME, plaintext size, SHA-256, and timestamps. User filenames are never persisted. Removal
   sets `deleted_at`; it hides the record from normal lists and downloads while retaining both the row and object under
   the existing legal/financial retention obligations. No Vault object is physically purged by this feature.
4. **Authorization and confidentiality.** `law.vault.view` and `law.vault.manage` use the existing profile-permission
   system. Related case ids must resolve through `LegalCase::find_visible` and `LegalCasePolicy`; hidden or cross-firm
   ids return 404 on direct actions. Lists mask inaccessible case-linked documents as `Processo restrito` and omit
   the linked case/contact ids, title, kind, size, uploader, MIME type, and hash. A direct download or removal of an
   inaccessible item returns 404. Contact links are checked against the active firm's `ContactPolicy`.
5. **Access log.** `vault_access_logs` is append-only and stores only firm, document, user ids, one of `view`,
   `download`, `upload`, or `delete`, and a timestamp. It has no content, title, filename, case number, or request data.
   Database triggers reject updates, deletes, and truncation.
6. **Filing proofs.** New proof files use the Vault encryption protocol and carry a `source_filing_proof_id` link.
   `vault:migrate-filing-proofs` can be run repeatedly: it verifies the source hash and size, writes and re-verifies an
   encrypted target, removes the source object, then updates the proof row. If interrupted, the proof link lets the next
   run reuse the completed target. `FilingProof::contents` remains backward compatible until every old proof moves.
   Sealed-case protocol numbers and return reasons remain encrypted and continue to follow case sealing. Vault file
   ciphertext does not change when a case is sealed or unsealed.
7. **Key rotation.** `sealed:rotate-keys` re-wraps each Vault data key and re-encrypts document titles under the new
   `APP_KEY`. File ciphertext is unchanged, and old keys in `APP_PREVIOUS_KEYS` allow rotation to resume safely.

## Consequences

- Laravel Cloud buckets and compatible S3 providers receive ciphertext only. Backups must include the Vault bucket or
  the local `storage/app/private/vault` directory and the application key material needed to unwrap file keys.
- Downloads buffer up to 10 MiB of plaintext in application memory, matching the upload cap and current framework
  storage API. A larger GED limit would need streaming authenticated encryption.
- Filing proofs remain non-deletable through the Vault because deadline evidence is retained; their proof workflow
  remains the source of their review and lifecycle state.
- Case-expense receipts keep the dedicated encrypted disk and retention service from ADR 0041. They can be linked to
  Vault in a later migration without changing this file-encryption format.
