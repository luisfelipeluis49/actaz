# ADR 0049: RAG and Firm Memory over Firm Work (pgvector)

- **Status:** Accepted
- **Date:** 2026-12-05
- **Issue:** [#56](https://github.com/luisfelipeluis49/actaz/issues/56)
- **Related:** [ADR 0046](0046-llm-provider-and-crates.md), [ADR 0047](0047-vault.md), [ADR 0014](0014-sealed-cases-encryption-and-visibility.md), #52 (agent runtime), #57 (multimodal/OCR)

## Context

ActaZ agents need retrieval-augmented generation (RAG) over each firm's own documents, cases, publications, and explicit firm memory, while strictly preserving multi-tenant isolation, `segredo de justiça` (Art. 189 CPC, AGENTS.md §5.3), LGPD minimization, and human-in-the-loop approval (AGENTS.md §5.6).

## Decision

1. **pgvector setup & operations.**
   - Migration `2026_12_05_000500_create_rag_and_firm_memory.rs` runs `CREATE EXTENSION IF NOT EXISTS vector` (no-op when already installed on managed/non-superuser databases).
   - `rag_chunks.embedding` uses `vector(1536)` with an HNSW cosine index (`USING hnsw (embedding vector_cosine_ops)`), staying within pgvector 0.6.0's 2,000-dimension HNSW limit.
   - **Local development:** install `postgresql-16-pgvector` (with `CREATE EXTENSION IF NOT EXISTS vector` pre-created in `template1` and test databases).
   - **CI:** `.github/workflows/ci.yml` uses `pgvector/pgvector:pg18`.
   - **Laravel Cloud:** managed PostgreSQL on Laravel Cloud supports the `pgvector` extension via `CREATE EXTENSION IF NOT EXISTS vector`.

2. **Sources indexed & strict exclusions.**
   - **Indexed** (only when AI is enabled for the firm):
     - `vault_document`: Vault documents with extractable text (`application/pdf` text streams, DOCX `word/document.xml` via Central Directory ZIP parsing, `text/plain`). Image-only/scanned files return `None` and are skipped here for #57 (OCR/multimodal).
     - `legal_case`: unsealed case title, subject, opposing party, and description. (There is no case-movements model yet; indexing case movements is deferred until that model exists.)
     - `publication`: non-discarded publications not linked to a sealed case.
     - `firm_memory`: `approved` firm-wide or personal memory entries.
   - **Never indexed:** sealed cases (`is_sealed = true`) or any document/publication linked to a sealed case, court credentials, finance credentials, erased/deleted records, or `proposed`/`rejected` memory entries.

3. **Chunking, embedding model, and width.**
   - Text is split into UTF-8-safe overlapping chunks (`CHUNK_MAX_CHARS = 1200`, `CHUNK_OVERLAP_CHARS = 200`) preferring whitespace boundaries, well below `gemini-embedding-001`'s 2,048-token limit.
   - Indexing uses `EmbeddingPurpose::Document` (`RETRIEVAL_DOCUMENT`); search uses `EmbeddingPurpose::Query` (`RETRIEVAL_QUERY`).
   - Both document and query vectors use `DEFAULT_EMBEDDING_DIMENSIONS = 1536`, are L2-normalized before storage/query, and `embedding_model` + `embedding_dimensions` are persisted on every `rag_chunks` row so incompatible vector spaces are never mixed.
   - Indexing is idempotent by SHA-256 `content_hash` + `embedding_model` + `embedding_dimensions`.

4. **Encryption at rest & residual risk.**
   - Chunk prose (`rag_chunks.content_encrypted`) and memory prose (`firm_memories.content_encrypted`) are encrypted at rest with `APP_KEY` (`Encrypted<String>`) and re-encrypted by `sealed:rotate-keys`.
   - **Residual risk:** `rag_chunks.embedding` (`vector(1536)`) is stored in plaintext so pgvector's HNSW index can compute cosine distance in SQL. While raw vectors cannot directly reconstruct arbitrary source prose, an attacker with database read access could infer semantic similarity against known probe vectors. This risk is mitigated by never embedding sealed cases or credentials, enforcing firm-scoped SQL pre-filtering, and re-checking per-hit visibility in Rust.

5. **Purge rules.**
   - Sealing a case (`LegalCase::write_text(..., true)`) purges all chunks for that case and any linked Vault documents/publications in the same transaction.
   - Soft-deleting (`vault::soft_delete`) or erasing (`retention`) a Vault document or scrubbing a publication (`retention`) purges its chunks in the same database transaction.
   - Discarding a publication (`law::publications::dismissals::store`) purges its chunks.
   - Deleting or rejecting a `FirmMemory` purges its chunks in the same transaction.
   - Disabling AI for a firm calls `rag::purge_firm(firm_id)` to remove all chunks for that firm.

6. **Search & visibility.**
   - `rag::search` checks the AI gate (`rag::is_ai_enabled`) before calling `provider.embed` (returning empty results with zero embed requests when disabled), pre-filters in SQL by `firm_id`, `embedding_model`, `embedding_dimensions`, permitted `source_type`s, unsealed cases, non-deleted/non-erased Vault documents, and approved visible memories, then re-checks every hit in Rust (`LegalCasePolicy::view`, `VaultDocumentPolicy::view`, `FirmMemoryPolicy::view_any`) fail-closed. Query text is never logged.

7. **Firm memory & #52 coordination.**
   - `Memória do escritório` (`/erp/juridico/memoria`) lets users with `law.memory.manage` add, edit, and delete `firm` or `personal` entries, and approve/reject agent-proposed entries (`status = 'proposed'`).
   - `rag::is_ai_enabled` currently gates on `GEMINI_API_KEY` + `GEMINI_PAID_SERVICES` with a `TODO(#52)` to also check the firm-level "IA no ERP" opt-in once #52 merges. Registering `buscar_documentos` in the #52 agent tool registry is deferred until after #52 merges.
