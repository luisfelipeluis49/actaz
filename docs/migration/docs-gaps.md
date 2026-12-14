# DOCS Migration Gaps and Stand-ins

This document tracks temporary stand-ins and deferred capabilities for the DOCS slices so future slices close every boundary cleanly before cutover.

## Slice 1 — Vault (`Cofre`, Issue #287)

| Area | Stand-in / Current State | Target Slice / Owner |
| --- | --- | --- |
| GED lifecycle routes | `Erp/Law/Vault` props expose `allowed_transitions`, `versions`, and `lifecycle_logs` from `support/vault`, `models`, and `handlers/vault/index.go`, while the GED mutation endpoints (`POST /erp/juridico/documentos/{id}/ciclo`, `/reabrir`, `/versoes`, `/versoes/{v}/restaurar`, `/verificar-integridade`, `/bloqueio-legal`, `/digitalizacao`, `/adm/eliminacao-documentos*`) are deferred. | DOCS Slice 2 (GED Lifecycle & Disposal) |
| Electronic signatures | `support/vault.SoftDelete` queries `signature_requests` directly to reject deletion when pending signatures exist. Full signing workflows (`POST /erp/juridico/assinaturas*`, provider webhooks, ZapSign sync, and signature status badges) are deferred. | DOCS Slice 3 (Signatures) |
| Document templates & obligations | `support/vault.PurgeCase` already scrubs `document_generations.values_encrypted` on retention erasure; template management, generation HTTP routes, and `document_obligations` endpoints are deferred. | DOCS Slice 4 (Templates & Obligations) |
| Filing proof HTTP endpoints | `support/vault` implements `StoreFilingProof`, `ProofContents`, `ProofProtocolNumber`, `MigrateOneProof`, `ResealForCase` (hooked into `legalcase.OnSealChange`), and `commands.VaultMigrateFilingProofs` (`vault:migrate-filing-proofs`), whereas deadline filing HTTP routes (`POST /erp/juridico/prazos/{id}/protocolo`, `GET /erp/juridico/prazos/{id}/comprovantes/{proof_id}`) remain in the Deadlines slice. | LAW-DEADLINES |
| RAG reindexing hook | `support/vault.SoftDelete` and `PurgeCase` delete matching `rag_chunks` rows directly in SQL; automatic queuing of document indexing jobs on Vault upload/versioning awaits the AI/RAG worker slice. | AI / RAG |
| Key rotation command | `support/sealed` already registers `vault_documents.data_key_encrypted`, `vault_document_versions.data_key_encrypted` (`actaz.vault_key_rotation`, `AADIDColumn: "document_id"`), and all GED encrypted text columns, and `support/vault.RotateEncryptedFields` delegates to `sealed.Rotate`. Filing proof legacy column re-encryption is covered by `sealed:rotate-keys` via `filing_proofs` once migrated/sealed in the Vault envelope. | Platform / Crypto |
