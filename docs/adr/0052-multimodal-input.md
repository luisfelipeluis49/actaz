# ADR 0052: Multimodal Input, Inline Transport, and Vault Transcription

- **Status:** Accepted
- **Date:** 2026-12-05
- **Issue:** [#57](https://github.com/luisfelipeluis49/actaz/issues/57)
- **Related:** [ADR 0046](0046-llm-provider-and-crates.md) (Gemini provider), [ADR 0047](0047-vault.md) (Vault), [ADR 0048](0048-agent-runtime.md) (Agent runtime), [ADR 0049](0049-rag-and-firm-memory.md) (RAG & firm memory)

## Context

Agent sessions (#52, ADR 0048) currently accept text prompts only, and the RAG indexer (#56, ADR 0049) skips scanned/image-only PDFs, images, and audio because deterministic text extraction returns `None`. Meanwhile, the Gemini adapter (#11, ADR 0046) already maps MIME types to Interactions API content blocks (`document`, `image`, `audio`, `video`), and the Vault (#59, ADR 0047) provides firm-scoped AES-256-GCM encrypted storage with header-only CSRF (`secure_upload_csrf`) and bounded in-memory multipart parsing.

We need to:
1. Allow users to attach PDFs, images, audio (including browser `MediaRecorder` recordings), and supported video to Assistente prompts, storing every attachment encrypted in the Vault.
2. Send attachments to `LlmProvider` within Gemini's inline request limits while strictly blocking sealed-case files (AGENTS.md §5.3) and recording id/MIME/size-only audit metadata.
3. Transcribe/OCR scanned PDFs, images, and audio in the Vault via `LlmProvider` when the AI gate is enabled, storing the transcript encrypted for RAG indexing, key rotation, and erasure.

## Verified Gemini Limits and Supported MIME Types

Checked against official Google AI documentation (`ai.google.dev`) on 2026-12-05:

- **Inline payload limits:**
  - General Gemini API inline data limit is **100 MB** total request payload (base64-encoded), and **50 MB** per PDF file ([Document understanding](https://ai.google.dev/gemini-api/docs/document-understanding), [Files API](https://ai.google.dev/gemini-api/docs/files)).
  - The **Interactions API** documentation recommends **20 MB** total request size for inline base64 data (images, audio, documents) and using the Files API (`files.upload`) above that threshold or for multi-turn file reuse ([Interactions API](https://ai.google.dev/gemini-api/docs/interactions)).
- **Supported MIME types (aligned with `src/services/agents/gemini.rs`):**
  - **Document:** `application/pdf`
  - **Images:** `image/jpeg`, `image/png`, `image/webp`, `image/heic`, `image/heif` ([Image understanding](https://ai.google.dev/gemini-api/docs/image-understanding))
  - **Audio:** `audio/wav`, `audio/mp3`, `audio/mpeg`, `audio/aiff`, `audio/aac`, `audio/ogg`, `audio/flac`, `audio/m4a`, `audio/l16`, `audio/opus`, `audio/alaw`, `audio/mulaw`, `audio/webm` ([Audio understanding](https://ai.google.dev/gemini-api/docs/audio))
  - **Video:** `video/mp4`, `video/mpeg`, `video/mov`, `video/avi`, `video/x-flv`, `video/mpg`, `video/webm`, `video/wmv`, `video/3gpp` ([Video understanding](https://ai.google.dev/gemini-api/docs/video-understanding#supported-formats))

## Decision

### 1. Transport Choice: Inline Base64 Content Parts (No Files API)

`ContentPart` in `src/services/agents/mod.rs` is extended with `Document { mime_type, data }`, `Audio { mime_type, data }`, and `Video { mime_type, data }` alongside `Text`, `Image`, and `File`. `GeminiProvider` serializes inline parts as `{ "type": "document" | "image" | "audio" | "video", "mime_type": ..., "data": "<base64>" }`.

We **do not** use the Gemini Files API (`files.upload`) in this issue:
- Vault already caps each file at **10 MiB** (`MAX_DOCUMENT_BYTES = 10 * 1024 * 1024`).
- Assistente runs enforce **max 5 attachments per prompt** (`MAX_ATTACHMENTS_PER_RUN = 5`) and **max 15 MiB total raw bytes per prompt** (`MAX_INLINE_REQUEST_RAW_BYTES = 15 * 1024 * 1024`), which base64-encodes to ~20 MiB — within the Interactions API's 20 MB inline guideline and well below the 100 MB / 50 MB PDF ceiling.
- Inline transport avoids uploading client files to Google's 48-hour Files API storage, minimizing external retention under LGPD.
- Requests exceeding per-file (10 MiB), count (5), or total raw size (15 MiB) limits are rejected server-side with a pt-BR validation error.

### 2. Secure Upload, Sniffing, and Vault Linkage

- `POST /erp/juridico/agentes` and `POST /erp/juridico/agentes/{id}/runs` use `LimitUploads::megabytes(16)` and `secure_upload_csrf` middleware (ADR 0047), parsing multipart bodies in memory via `secure_upload::parse_multi` so Laravel never stages plaintext temp files. Plaintext `application/x-www-form-urlencoded` requests (prompts with no attachments) continue to work through the same handler.
- Server-side content sniffing (`vault::sniff_multimodal_mime`) validates magic bytes (PDF, JPEG, PNG, WebP, HEIC/HEIF, MP3/ID3, WAV/RIFF, OGG, M4A/MP4 ISO-BMFF, WebM/EBML) and rejects unsupported or spoofed files before storage.
- Each attachment is stored encrypted in the Vault (`vault_documents`, `kind = 'other'`), linked to the session's `legal_case_id` (if any), access-logged (`upload`), and recorded in `agent_run_attachments` (`firm_id`, `session_id`, `run_id`, `vault_document_id`, `mime_type`, `size_bytes`).

### 3. Sealed-Case Isolation and Audit

- **Sealed cases (AGENTS.md §5.3):** Files linked to a sealed case (`is_sealed = true`) are **never** decrypted or sent to `LlmProvider`.
  - At upload/run-creation time, attaching files to a sealed-case session is rejected with a clear pt-BR explanation.
  - As defense-in-depth, `agent_runtime::runner` re-checks `case_context::resolve_case` for both `run.legal_case_id` and each attachment's `doc.legal_case_id` before decrypting; if sealed or missing, the attachment is never decrypted or sent and the run records a pt-BR notice explaining why.
- **Audit:** `agent_messages.attachments_json` records only `[{ "vault_document_id", "mime_type", "size_bytes" }]` on the LLM call message — never file content, titles, or filenames.

### 4. Background Transcription / OCR for RAG

- `vault_documents` gains `transcript_encrypted TEXT`, `transcript_model VARCHAR(100)`, and `transcribed_at TIMESTAMPTZ`.
- When `IndexRagSource` processes an active, unsealed `VaultDocument` whose `rag::extract::extract_text` returns `None` (scanned PDF, image, or audio), it checks `vault_documents.transcript_encrypted`:
  - If a transcript is already stored, it indexes `{title}\n\n{transcript}`.
  - Otherwise, if the AI gate (`rag::is_ai_enabled`) is on and the document is unsealed, it dispatches `TranscribeVaultDocument { firm_id, document_id }`.
- `TranscribeVaultDocument` re-checks the AI gate, `deleted_at`/`erased_at`, and `is_case_sealed_or_missing`, decrypts the Vault file, calls `LlmProvider::complete` (`ModelTier::Fast`) for verbatim pt-BR OCR/transcription, encrypts and saves `transcript_encrypted`, and dispatches `IndexRagSource`.
- **Sealed cases:** never transcribed. Case sealing clears `transcript_encrypted` alongside purging `rag_chunks`.
- **Erasure & Key Rotation:** `retention.rs` clears `transcript_encrypted`, `transcript_model`, and `transcribed_at` on case erasure; `vault::rotate_encrypted_fields` re-wraps `transcript_encrypted` under `sealed:rotate-keys`.

## Consequences

- `src/services/agents/` stays at 2 files and data-agnostic (`tests/sealed_cases.rs` guard intact).
- `src/services/agent_runtime/` stays at 6 files (`tests/agent_runtime.rs` guard intact).
- Browser audio recording uses `MediaRecorder` (`audio/webm` or `audio/ogg`) with a pt-BR UI in Assistente and no third-party audio dependencies.
- Supporting files larger than 10 MiB / 15 MiB total in a future issue will require adding Gemini Files API upload with explicit retention cleanup.
