# DOCS Migration Gaps and Stand-ins

This document tracks temporary stand-ins and deferred capabilities for the DOCS slices so future slices close every boundary cleanly before cutover.

## Slice 1 — Vault (`Cofre`, Issue #287)

| Area | Stand-in / Current State | Target Slice / Owner |
| --- | --- | --- |
| Electronic signatures | Complete in DOCS Slice 5 (`models.SignatureRequest`, `policies/signature_request.go`, `support/signingapi/`, `services/signing/`, `handlers/signatures/`, `handlers/webhooks/signatures.go`). | Complete (#287) |
| Document templates & obligations | `support/vault.PurgeCase` and `EraseDocumentAndVersions` already scrub `document_generations.values_encrypted` and `document_obligations` on retention/disposal erasure; template management, generation HTTP routes, and `document_obligations` endpoints are deferred. | DOCS Slice 4 (Templates & Obligations) |
| Filing proof HTTP endpoints | `support/vault` implements `StoreFilingProof`, `ProofContents`, `ProofProtocolNumber`, `MigrateOneProof`, `ResealForCase` (hooked into `legalcase.OnSealChange`), and `commands.VaultMigrateFilingProofs` (`vault:migrate-filing-proofs`), whereas deadline filing HTTP routes (`POST /erp/juridico/prazos/{id}/protocolo`, `GET /erp/juridico/prazos/{id}/comprovantes/{proof_id}`) remain in the Deadlines slice. | LAW-DEADLINES |
| RAG reindexing hook | `support/vault.SoftDelete`, `PurgeCase`, and `ApproveDisposal` delete matching `rag_chunks` rows directly in SQL; automatic queuing of document indexing jobs on Vault upload/versioning awaits the AI/RAG worker slice. | AI / RAG |
| Key rotation command | `support/sealed` already registers `vault_documents.data_key_encrypted`, `vault_document_versions.data_key_encrypted` (`actaz.vault_key_rotation`, `AADIDColumn: "document_id"`), `document_requirements`, `document_validation_results`, and all GED encrypted text columns, and `support/vault.RotateEncryptedFields` delegates to `sealed.Rotate`. Filing proof legacy column re-encryption is covered by `sealed:rotate-keys` via `filing_proofs` once migrated/sealed in the Vault envelope. | Platform / Crypto |

## Slice 2 — GED Lifecycle, Disposal & Document Validation (Issue #287)

| Area | Stand-in / Current State | Target Slice / Owner |
| --- | --- | --- |
| LGPD contact export (`vault_documents`) | `support/vault.ExportContactVaultDocuments` implements the exact non-confidential, unsealed Vault metadata query for a contact export package; wiring it into the full contact export ZIP/summary service awaits the Platform LGPD export wave. | PLATFORM (LGPD Requests) |
| SoD override HTTP endpoint | `support/sod` implements `DocumentApprove`, `DisposalTwoPerson`, `EnforceOnField`, and `RelaxRule` (`sod_overrides`); administrative HTTP routes to relax/restore SoD rules await the Platform SoD settings wave. | PLATFORM (SoD) |
| Multimodal AI provider & routing | `services.Services.DocumentValidator` (`support/docvalidation/provider.Provider`) is nil by default (falling back cleanly to manual validation in `jobs.ValidateDocumentRequirement`) until the AGENTS wave wires the Gemini multimodal transport and monthly token routing/budget tracking (`ai_usage_events`). | AGENTS |
| Agent tool `documentos_exigidos` | `support/docvalidation.InspectCaseRequirements` implements the sealed-safe read contract (`SealedPlaceholder` on sealed cases, latest findings without file bytes on open cases) ready to be mounted by the AGENTS runtime tool registry. | AGENTS |
| Contact erasure & member removal callers | `support/docvalidation.ScrubForContact` and `support/docvalidation.ScrubForMember` implement lead deletion, client anonymization scrubbing, and departing-member review-note scrubbing; `support/docvalidation.ScrubForCaseOnSeal` and `support/vault.PurgeCase` are already wired into case sealing and case retention erasure, while CRM contact erasure/sweep and Platform member removal must call `ScrubForContact` / `ScrubForMember` when those workflows land. | CRM Retention & PLATFORM (Member Removal) |
| Client portal document upload | Staff-side `documentos-exigidos` routes and dossier integration (`handlers/docreqs/`, `handlers/cases/show.go`) are complete; client portal upload (`POST /erp/juridico/processos/{case_id}/documentos-exigidos/{id}/portal` and portal token endpoints) awaits the Client Portal slice. | CRM / Portal |

## Slice 3 — Document Obligations (`Vencimentos`, Issue #287)

| Area | Stand-in / Current State | Target Slice / Owner |
| --- | --- | --- |
| Stale `sending` signature sweep | `jobs.SweepDocumentObligations` runs both `obligations.Sweep` and `signing.SweepStaleSending`. | Complete (#287) |
| Daily scheduler registration | `jobs.SweepDocumentObligations` is registered in `bootstrap.Options().Jobs` (`document_obligations.sweep`); cron schedule wiring (`11:00` UTC) awaits the Go scheduler/worker cutover. | Platform / Scheduler |

## Slice 4 — Document Templates & Clauses (`Modelos`, Issue #287)

| Area | Stand-in / Current State | Target Slice / Owner |
| --- | --- | --- |
| LGPD contact erasure & export callers | `support/vault.PurgeCase` and `support/vault.EraseDocumentAndVersions` already scrub `document_generations.values_encrypted` + `scrubbed_at`, and `support/sealed.Rotate` re-wraps `document_generations.values_encrypted`. The `/adm/lgpd/{id}/decisao-eliminacao` HTTP flow and full contact LGPD export ZIP (`document_generations` summary) await the Platform LGPD Requests wave. | PLATFORM (LGPD Requests) |
| Electronic signatures (`signatures.rs`) | Complete in DOCS Slice 5; all 98 DOCS tests in `test-map.md` are mapped and passing (`#287` complete). | Complete (#287) |

## Slice 5 — Electronic Signatures (`Assinaturas`, Issue #287)

All 98 `DOCS` tests in `docs/migration/contract/test-map.md` are now mapped and complete, closing Issue `#287`.

| Area | Stand-in / Current State | Target Slice / Owner |
| --- | --- | --- |
| LGPD export, contact merge & member removal callers | `services/signing.ExportForContact`, `MergeContactIn`, and `PseudonymizeMemberIn` implement the exact contract and `ScrubContactIn` is wired into `services/crmretention`; full contact LGPD export ZIP, CRM dedupe merge, and member-removal callers await their respective Platform/CRM waves. | PLATFORM (LGPD Requests / Member Removal) & CRM Dedupe |
| RAG reindexing on signed version | `services/signing.finalizeSigned` attaches the signed PDF as a new Vault version; queuing a RAG index job awaits the AI/RAG worker slice. | AI / RAG |
