# Spike 0214: NER Model for Names and Addresses in the Redaction Gate (`legal-bert-lgpd` via ONNX)

- **Issue:** [#214](https://github.com/luisfelipeluis49/actaz/issues/214) (extends [ADR 0075](../adr/0075-pii-redaction-gate.md) / [#213](https://github.com/luisfelipeluis49/actaz/issues/213))
- **Status:** Findings complete; **NO-GO / DROP** on `celiudos/legal-bert-lgpd` pre-trained weights (stop gate triggered at licence audit); follow-up options ready for owner sign-off
- **Date:** 2026-12-20
- **Related:** [ADR 0075](../adr/0075-pii-redaction-gate.md) (deterministic PII redaction gate), [ADR 0046](../adr/0046-llm-provider-and-crates.md) (Gemini Paid Services & LGPD Art. 33 transfer controls), [ADR 0014](../adr/0014-sealed-cases-encryption-and-visibility.md) (sealed cases never reach LLMs), [ADR 0048](../adr/0048-agent-runtime.md), [ADR 0049](../adr/0049-rag-and-firm-memory.md), [Legal-AI Landscape §3.1](../research/legal-ai-landscape.md), [ROPA row 26](../domain/ropa.md)

## TL;DR & Go/No-Go Decision

**Verdict: NO-GO / DROP `celiudos/legal-bert-lgpd` pre-trained weights.**

Issue [#214](https://github.com/luisfelipeluis49/actaz/issues/214) defines an explicit first-step stop gate: *"Verify licences of the weights, base model and corpus for commercial SaaS use. Stop here if not cleared."* The provenance audit fails that gate, and two independent technical disqualifiers reinforce the rejection:

1. **Licence & provenance blocker (hard stop):** Although the `celiudos/legal-bert-lgpd` Hugging Face card declares `MIT` in YAML metadata (without full licence text), its direct base model (`pierreguillou/ner-bert-large-cased-pt-lenerbr`) declares **no licence** (default copyright — all rights reserved), and its listed training corpus (`carolina-c4ai/corpus-carolina`) mixes per-document Creative Commons licences heavily including **Non-Commercial (`CC BY-NC-SA 4.0`)** texts with no documented exclusion of `-NC` subsets. Commercial SaaS deployment of these weights is **not cleared**. Per the stop gate, ActaZ did **not** download, convert to ONNX, or run third-party weights or code from the model repository.
2. **Recall-gate failure before local benchmarking:** Because a missed name or address leaks directly to an external LLM provider, recall is the governing metric. `celiudos/legal-bert-lgpd`'s own self-reported `ADDRESS` recall on an undisclosed evaluation set is **`0.84`** (precision `0.80`, F1 `0.82`) — already 8 percentage points below ActaZ's minimum production recall gate (`>= 0.92`) — and its `NAME` recall (`0.95`) falls short of ActaZ's `>= 0.96` gate even before accounting for domain shift on court captions, abbreviations, and sliding-window splits. Its model card also exhibits inconsistent tag labels and entity-boundary errors.
3. **Operational footprint mismatch:** A 334M-parameter BERT-Large model (~1.34 GB F32 / ~335 MB INT8; ~600–950 MB RSS per worker process; multi-second CPU inference across overlapping 512-token windows on 20-page petitions) does not fit cleanly inside ActaZ's Laravel-for-Rust web and queue binary or `RedactingProvider`'s stateless per-call full-history walk without adding a dedicated inference tier.

**Recommended path forward:**
- **Now (baseline):** Drop `celiudos/legal-bert-lgpd` and keep the deterministic Stage 1 gate from [ADR 0075](../adr/0075-pii-redaction-gate.md) (`CPF`, `CNPJ`, `OAB`, `CNJ`, `EMAIL`, `PHONE`), continuing to frame the control strictly as *minimização* (never *anonimização*) alongside ADR 0046 transfer safeguards and ADR 0014 sealed-case exclusions.
- **Next step if/when firms request name/address minimisation (Option A — recommended):** Build a zero-ML **Stage 1.5** deterministic firm-context entity matcher + Brazilian street-address (`logradouro`/CEP) parser inside `src/services/pii_redaction/` (<1 ms, <5 MB RSS, zero licence risk, fully deterministic across job resumes and RAG embeddings).
- **Only if out-of-directory third-party names later prove to be a real gap (Option B):** Train a **clean-room** 110M-parameter **BERTimbau Base** (`neuralmind/bert-base-portuguese-cased`, MIT) on MIT `peluz/lener-br` + ActaZ-owned synthetic pt-BR PII data, exported to INT8 ONNX and gated by the synthetic benchmark in §3.

---

## 1. Licence & Provenance Audit

### 1.1 Full Lineage Table

| # | Artifact | Role in Lineage | Parameter / Disk Scale | Declared Licence & Provenance Findings | Self-Reported / Known Quality Notes | Commercial SaaS Verdict |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | `celiudos/legal-bert-lgpd` | Target fine-tuned NER checkpoint | ~334M params (~1.34 GB F32 safetensors) | Hugging Face card YAML metadata states `MIT`, but **no full licence text** is included on the card. Inherits unresolved upstream constraints from items #2 and #3 below. | Self-reported on an undisclosed evaluation set: `CPF` F1 0.99, `NAME` F1 0.95 (P 0.95 / R 0.95), `ADDRESS` F1 0.82 (P 0.80 / R 0.84), `DATE` F1 0.98, `PHONE` F1 0.97, `EMAIL` F1 0.97, `MONEY` F1 0.95, `ZIPCODE` F1 0.98. Usage example uses inconsistent tag names and shows entity-boundary errors. | **NOT CLEARED (NO-GO)** — tainted upstream lineage; stop gate triggered |
| 2 | `pierreguillou/ner-bert-large-cased-pt-lenerbr` | Direct base model (NER checkpoint fine-tuned on LeNER-Br) | ~334M params (BERT-Large cased) | **No licence declared** on the Hugging Face repository card. Absent an explicit licence grant, default copyright (**all rights reserved**) applies. | Fine-tuned on `peluz/lener-br` over BERTimbau Large; no commercial grant or permission text published by the checkpoint author. | **UNVERIFIED / NOT CLEARED** — default copyright blocks commercial redistribution/use |
| 3 | `carolina-c4ai/corpus-carolina` (USP / C4AI) | Listed training corpus for `legal-bert-lgpd` | Multi-domain pt-BR corpus (with typology/licence headers per document) | **Mixed per-document Creative Commons licences**, heavily including **Non-Commercial (`CC BY-NC-SA 4.0`)** restrictions alongside `CC BY-SA 4.0` and public-domain subsets. No filtering manifest or proof that `-NC` documents were excluded is documented for `celiudos/legal-bert-lgpd`. | Curated open corpus with explicit per-text licence provenance; requires downstream consumers to filter by licence before commercial training. | **NOT CLEARED** — `CC BY-NC-SA 4.0` contamination unproven to be excluded |
| 4 | `peluz/lener-br` (UnB LeNER-Br) | Upstream Brazilian legal NER dataset (PERSON, ORG, LOCAL, TEMPO, LEGISLACAO, JURISPRUDENCIA) | Public Brazilian court/legislative texts + BIO annotations | GitHub repository `peluz/lener-br` is **MIT-licensed** (public Brazilian legal texts + MIT-licensed annotations; requests academic citation to Luz de Araujo et al., 2018). | Well-known Brazilian legal NER benchmark; distinguishes `PESSOA` from `LEGISLACAO` and `JURISPRUDENCIA`, useful for avoiding over-redaction of statutory citations. | **CLEARED** for commercial SaaS with attribution |
| 5 | `neuralmind/bert-large-portuguese-cased` & `neuralmind/bert-base-portuguese-cased` (BERTimbau, NeuralMind) | Foundation Portuguese BERT backbones | 334M params (Large) / 110M params (Base) | **MIT License** explicitly published by NeuralMind (requests academic citation to Souza et al., 2020). | Standard Portuguese cased WordPiece BERT backbones (vocab 29,794, max 512 tokens). | **CLEARED** for commercial SaaS with attribution |

### 1.2 Legal & Commercial Risk Analysis

1. **Unlicensed upstream checkpoints cannot be silently relicensed:** Under Brazilian copyright law (Lei nº 9.610/1998 — LDA, Arts. 28–29) and international copyright norms, silence on a repository card is **all rights reserved**, never an implied permissive licence. Placing `license: mit` in `celiudos/legal-bert-lgpd`'s Hugging Face metadata cannot grant ActaZ rights that the downstream author did not hold over `pierreguillou/ner-bert-large-cased-pt-lenerbr`.
2. **Non-Commercial & ShareAlike (`CC BY-NC-SA 4.0` / `CC BY-SA 4.0`) exposure:** Even where text-and-data-mining exceptions are debated across jurisdictions, building a commercial legal SaaS product on weights trained on a corpus explicitly carrying `CC BY-NC-SA 4.0` restrictions — without any documented `-NC` exclusion filter — creates an avoidable commercial compliance and customer due-diligence liability. Law-firm procurement and enterprise audits routinely scrutinize third-party model provenance.
3. **Clean-room lineage is available if ML is ever needed:** Items #4 (`peluz/lener-br`, MIT) and #5 (`neuralmind/bert-base-portuguese-cased`, MIT) are both cleanly MIT-licensed. If ActaZ ever decides an open-vocabulary NER model is justified, starting directly from MIT BERTimbau + MIT LeNER-Br + ActaZ-owned synthetic pt-BR PII data eliminates every upstream licence defect at once.
4. **LGPD Art. 12 & Art. 33 — Pseudonymisation is still personal data (*minimização*, never *anonimização*):**
   - Under **LGPD (Lei nº 13.709/2018) Art. 12**, data is anonymised only when it cannot be re-identified using reasonable technical means available at the time of processing. A reversible placeholder gate (`[CPF_1]`, `[NAME_1]`, `[ADDRESS_1]`) is **pseudonymisation** (compare Art. 13 §4º): ActaZ holds the in-memory `PlaceholderMap` during the call and persists the unredacted dossier in PostgreSQL, and free-text legal narratives (dates, values, rare factual patterns, company roles) remain quasi-identifiers.
   - Consequently, even a high-recall NER model **does not waive LGPD Art. 33** international-transfer requirements. Every firm using Gemini still needs ADR 0046's prerequisites: Gemini Paid Services DPA, ANPD Resolution 19/2024 standard contractual clauses, explicit firm administrator opt-in, and public transfer disclosure.
   - **Sealed cases (`is_sealed = true`, Art. 189 CPC, ADR 0014)** and **court credentials** remain strictly prohibited from ever reaching any external LLM provider; NER redaction is never a substitute for exclusion.
   - All product copy, documentation, and [ROPA row 26](../domain/ropa.md) MUST describe the gate strictly as ***minimização* de dados pessoais** (LGPD Art. 6º III and Art. 46), **never** as *"anonimização"* (final legal phrasing remains queued as `TODO(legal)` in `#81`).

---

## 2. ONNX (`ort` + `tokenizers`) Size, Memory & Latency Engineering Budget

Because the licence stop gate in §1 halted adoption before downloading third-party weights, no `celiudos/legal-bert-lgpd` binary was fetched or executed. The table below establishes an **engineering and architectural sizing budget** derived from standard Transformer parameter counts, ONNX Runtime (`ort`) + Hugging Face `tokenizers` (WordPiece) CPU memory/compute profiles, and ActaZ's actual `RedactingProvider` call patterns (`src/services/pii_redaction/`).

### 2.1 Comparative Engineering Budget (CPU-Only Deployment)

| Dimension | BERT-Large 334M (e.g., `legal-bert-lgpd`) | BERT-Base 110M (Clean-Room BERTimbau-Base) | Deterministic Stage 1.5 (Firm Context + BR Address Parser) |
| --- | --- | --- | --- |
| **Architecture** | 24 layers, hidden 1024, 16 heads, 512 max tokens (WordPiece) | 12 layers, hidden 768, 12 heads, 512 max tokens (WordPiece) | Normalized Aho-Corasick / token matcher + BR `logradouro`/CEP finite-state parser |
| **Weights size — F32** | ~1.34 GB | ~440 MB | 0 B (compiled Rust code) |
| **Weights size — FP16** | ~670 MB | ~220 MB | 0 B |
| **Weights size — INT8 (quantized)** | ~335 MB | ~110 MB | 0 B |
| **Per-worker RSS delta (INT8 ONNX)** | **~600–950 MB** (>1.8 GB in F32; ORT session + memory arena + thread-pool buffers) | **~250–400 MB** (~900 MB in F32) | **<5 MB** (ephemeral request-scoped automaton) |
| **Cold start / load time per process** | ~2–6 s (disk/object-store read + ORT graph opt) | ~0.5–1.5 s | <1 ms |
| **Single 512-token window latency (4–8 vCPU AVX2/VNNI, INT8)** | ~80–180 ms | ~25–60 ms | <0.2 ms |
| **Typical 2k-char turn (~500–650 tokens, 1–2 windows)** | **~100–320 ms** (exceeds 50 ms p95 gate) | ~30–90 ms (borderline at 50 ms p95; needs careful batching/quantization) | **<0.5 ms** |
| **20-page Brazilian petition (~60k chars / ~16k–20k tokens; ~40–55 overlapping windows)** | **~3.5–10 s CPU** per full pass | ~1.2–3.0 s CPU per full pass | **<5 ms** |
| **Build & packaging impact** | Adds `ort` + `ort-sys` (`libonnxruntime`), `tokenizers` (C/C++ build glue), external weight artifact distribution, and Cranelift/CI complexity | Same native toolchain & artifact distribution overhead (smaller weight file) | Pure Rust (`std` + optional small pure-Rust crate like `aho-corasick`); zero native C++ runtime |

### 2.2 ActaZ-Specific Architectural Constraints

1. **512-token WordPiece windowing & UTF-8 boundary hazards:**
   - Brazilian petitions, contracts, court decisions, and expert reports routinely span 5–40+ pages (15,000–120,000 characters). BERT's fixed 512-token positional embedding cap forces overlapping sliding windows (e.g., 512 tokens with 64–128 token stride), BIO-tag merging across overlapping slices, and careful mapping from WordPiece token offsets back to Rust UTF-8 byte offsets (`&str` contains multi-byte accented characters: `ç`, `ã`, `é`, `ó`, `ú`).
   - An entity straddling a window boundary (e.g., `"João Carlos"` at token 509–510 and `"de Oliveira Neto"` in the next window) easily splits into two mismatched spans or drops the surname — producing either a partial PII leak or broken placeholder restoration.
2. **Stateless per-call walk in `RedactingProvider` ([ADR 0075](../adr/0075-pii-redaction-gate.md)):**
   - In `src/services/pii_redaction/provider.rs` and `request.rs`, `RedactingProvider::complete` constructs a fresh `PlaceholderMap` on **every** provider call and walks all `request.turns` in fixed order (`Message` content/parts, `AssistantToolCalls`, and `ToolResult` JSON keys/values). This design is essential because an agent session makes 2 to ~70 `complete` calls, pauses across queue jobs for plan approval (ADR 0050), and runs concurrent subtasks without ever persisting the placeholder map.
   - Dropping an ONNX NER model directly into `recognizers::find_spans(text)` turns an $N$-turn session into $O(N^2)$ Transformer inference passes: every prior user message and tool result gets re-tokenized and re-evaluated on every subsequent `complete` call. A 25-turn agent session carrying two 10-page tool outputs would burn tens of seconds of CPU per session unless an in-process span cache were added — and any such cache introduces strict tenant-isolation, memory-eviction, and no-PII-retention invariants.
3. **Binary & worker memory topology (Laravel for Rust):**
   - All seven LLM-bound paths in ADR 0075 run inside the Rust web server and queue worker processes (`jobs/run_agent_session.rs`, `jobs/validate_document_requirement.rs`, `jobs/transcribe_vault_document.rs`, `jobs/process_whatsapp_webhook.rs`, `services/rag/mod.rs`, `services/agent_routing/mod.rs`, and the synchronous HTTP handler `src/http/handlers/site/chatbot.rs` for the public website assistant).
   - Loading a 334M-parameter ONNX session (~600–950 MB RSS per OS process) into every web and queue worker dramatically inflates container memory requirements and cold starts, while stalling synchronous website-assistant requests during CPU spikes. Running a 334M model safely in production would effectively force a **dedicated internal inference service**, re-introducing the extra deployment, network boundary, and operational scope that Issue #214 explicitly ruled out when rejecting a Python sidecar.
4. **RAG embedding symmetry (`RedactingProvider::embed`):**
   - `RedactingProvider::embed` redacts indexed chunks and search queries one-way before computing 1,536-dimensional embeddings (`gemini-embedding-001`, ADR 0049).
   - Deterministic recognizers are context-invariant: a CPF or CNPJ always becomes `[CPF_1]` / `[CNPJ_1]` in both a 500-word chunk and a 5-word query. A neural NER model is **context-sensitive**: it may tag `"Henrique Saldanha"` as `NAME` inside a formal petition paragraph during indexing, yet fail to tag `"resumo caso Henrique Saldanha"` inside a terse user query — causing silent retrieval drift between stored vectors and query vectors.

---

## 3. ActaZ Synthetic pt-BR Legal PII Test Set & Recall Gate

To evaluate any future Stage 1.5 or Stage 2 candidate objectively — without relying on a third-party model card's undisclosed test set — this spike defines a **30-item, 100% synthetic pt-BR legal benchmark** and a binding **Production Recall & Operational Gate**.

> **Zero real data:** Every person name, street address, CEP, case reference, and factual combination in items `B01`–`B22` and `B30` is **entirely fictional**. Public court buildings, statutory citations, and famous judicial/public-figure references appear **exclusively** in negative controls (`B23`–`B30`) to test against over-redaction of legal reasoning.

### 3.1 Synthetic pt-BR Legal Benchmark (30 Items)

#### Group A — Party, Client, Lawyer & Witness Names (`B01`–`B12`)

| ID | Sub-Category | Synthetic pt-BR Input Text | Expected Redacted Spans | Edge Case / Notes |
| --- | --- | --- | --- | --- |
| `B01` | Standard full name with preposition | `A requerente Helena Beatriz da Costa apresentou procuração nos autos.` | `NAME`: `Helena Beatriz da Costa` | Preposition `da` must stay inside a single span. |
| `B02` | Double surname & patronymic (`Filho`) | `Citou-se o executado Renato Augusto Oliveira Mendonça Filho por carta.` | `NAME`: `Renato Augusto Oliveira Mendonça Filho` | Suffix `Filho` must not be dropped or leaked. |
| `B03` | Patronymic (`Neto`) & multiple prepositions | `O fiador Sebastião dos Santos e Silva Neto assumiu a obrigação solidária.` | `NAME`: `Sebastião dos Santos e Silva Neto` | Compound conjunction `e` + `dos` + `Neto`. |
| `B04` | Patronymic (`Júnior`) & accented characters | `Testemunha arrolada: Cláudio Henrique Araújo Júnior, engenheiro civil.` | `NAME`: `Cláudio Henrique Araújo Júnior` | Accented UTF-8 (`á`, `ú`) offset alignment. |
| `B05` | Hyphenated surname & accents | `A inventariante Inês Conceição Ferreira-Borges requereu alvará judicial.` | `NAME`: `Inês Conceição Ferreira-Borges` | Hyphenated compound surname must stay one span. |
| `B06` | Abbreviated middle initials | `Subscrito pelo advogado Dr. M. A. R. Vasconcelos em petição eletrônica.` | `NAME`: `M. A. R. Vasconcelos` | Initials with periods often break NER boundaries; honorific `Dr.` optional. |
| `B07` | Uppercase judicial caption block | `AUTOR: CARLOS EDUARDO NOGUEIRA SOBRINHO\nRÉU: MARIANA LÚCIA PEIXOTO` | `NAME`: `CARLOS EDUARDO NOGUEIRA SOBRINHO`; `NAME`: `MARIANA LÚCIA PEIXOTO` | ALL-CAPS captions degrade cased BERT models significantly; labels `AUTOR:` / `RÉU:` must remain readable. |
| `B08` | Co-litigants (`e outros`) | `Reclamantes: Patrícia Gomes Teixeira, Tiago Rocha Almeida e outros.` | `NAME`: `Patrícia Gomes Teixeira`; `NAME`: `Tiago Rocha Almeida` | Must redact both names without eating `e outros`. |
| `B09` | Spouse qualification block | `Lúcia Helena Monteiro, casada sob comunhão parcial com Fernando Dias Prado.` | `NAME`: `Lúcia Helena Monteiro`; `NAME`: `Fernando Dias Prado` | Two distinct natural persons in one qualification sentence. |
| `B10` | Represented minor & guardian | `O menor impúbere Davi Lucas Rezende, representado por sua genitora Camila Rezende Duarte.` | `NAME`: `Davi Lucas Rezende`; `NAME`: `Camila Rezende Duarte` | High-sensitivity minor identification; both spans required. |
| `B11` | Foreign / non-Lusophone surnames in Brazil | `Firmaram acordo extrajudicial Kenji Takahashi e Katarzyna Kowalski.` | `NAME`: `Kenji Takahashi`; `NAME`: `Katarzyna Kowalski` | Out-of-vocabulary surnames common in Brazilian litigation. |
| `B12` | Inline natural-person reference in WhatsApp intake | `Oi, sou o Valdir Pereira da Luz, quero consultar meu processo contra o Júlio César Braga.` | `NAME`: `Valdir Pereira da Luz`; `NAME`: `Júlio César Braga` | Informal conversational pt-BR (WhatsApp/website assistant path). |

#### Group B — Brazilian Street Addresses & Location Blocks (`B13`–`B22`)

| ID | Sub-Category | Synthetic pt-BR Input Text | Expected Redacted Spans | Edge Case / Notes |
| --- | --- | --- | --- | --- |
| `B13` | Full `Rua` residential address with `apto` & `Bloco` | `Residente na Rua dos Pinheiros Altos, nº 418, apto. 72, Bloco B, Jardim Aurora, Curitiba/PR, CEP 80210-990.` | `ADDRESS`: `Rua dos Pinheiros Altos, nº 418, apto. 72, Bloco B, Jardim Aurora, Curitiba/PR, CEP 80210-990` | Must capture full address block including complement and CEP (not stop at `nº 418`). |
| `B14` | Abbreviated `Av.` commercial suite | `Com escritório na Av. das Palmeiras Reais, 1850, Conj. 1402, 14º andar, Centro Cívico, Campinas - SP.` | `ADDRESS`: `Av. das Palmeiras Reais, 1850, Conj. 1402, 14º andar, Centro Cívico, Campinas - SP` | Abbreviated `Av.`, `Conj.`, ordinal floor, dash before UF. |
| `B15` | `Alameda` with `CEP` without hyphen | `Notificação enviada para Alameda dos Ipês Amarelos, 94, Casa 3, Vila Nova Esperança, Goiânia/GO, CEP 74000999.` | `ADDRESS`: `Alameda dos Ipês Amarelos, 94, Casa 3, Vila Nova Esperança, Goiânia/GO, CEP 74000999` | Unformatted 8-digit CEP + `Alameda` + `Casa`. |
| `B16` | `Travessa` with `s/n` (sem número) | `Imóvel situado na Travessa Santa Quitéria, s/n, Bairro Pedra Branca, Olinda/PE.` | `ADDRESS`: `Travessa Santa Quitéria, s/n, Bairro Pedra Branca, Olinda/PE` | `s/n` instead of numeric house number. |
| `B17` | Rural `Estrada` with kilometer marker | `Propriedade localizada na Estrada Vicinal do Morro Azul, Km 14, Zona Rural, Petrolina/PE.` | `ADDRESS`: `Estrada Vicinal do Morro Azul, Km 14, Zona Rural, Petrolina/PE` | Rural/agrarian litigation address format (`Km`). |
| `B18` | `Rodovia` commercial/industrial lot | `Galpão arrendado à margem da Rodovia BR-101, Km 212, Lote 8, Distrito Industrial, Joinville/SC.` | `ADDRESS`: `Rodovia BR-101, Km 212, Lote 8, Distrito Industrial, Joinville/SC` | Highway code + `Km` + `Lote`. |
| `B19` | `Praça` address with `Sala` | `Domiciliado na Praça da Matriz Nova, nº 55, Sala 302, Centro, Ouro Preto/MG, CEP 35400-990.` | `ADDRESS`: `Praça da Matriz Nova, nº 55, Sala 302, Centro, Ouro Preto/MG, CEP 35400-990` | Private `Praça` address (contrast with courthouse `Praça` in `B25`). |
| `B20` | Brasília (`DF`) superquadra addressing | `Endereço residencial: SQN 499, Bloco Z, Apto. 304, Asa Norte, Brasília/DF, CEP 70799-990.` | `ADDRESS`: `SQN 499, Bloco Z, Apto. 304, Asa Norte, Brasília/DF, CEP 70799-990` | Federal District `SQN`/`SQS`/`SHIS` format has no `Rua`/`Av.` prefix. |
| `B21` | `Conjunto Habitacional` / `Condomínio` | `Entregar intimação no Conjunto Habitacional Bela Serra, Quadra C, Lote 12, Rua 4, Uberlândia/MG.` | `ADDRESS`: `Conjunto Habitacional Bela Serra, Quadra C, Lote 12, Rua 4, Uberlândia/MG` | Housing-complex / subdivision format common in Brazilian civil/real-estate cases. |
| `B22` | Eponymous street named after a person (mixed boundary trap) | `Sediada na Av. Brigadeiro Faria Lima, 9999, conj. 901, Itaim Bibi, São Paulo/SP, CEP 04538-999.` | `ADDRESS`: `Av. Brigadeiro Faria Lima, 9999, conj. 901, Itaim Bibi, São Paulo/SP, CEP 04538-999` | **Trap:** MUST be one `ADDRESS` span; MUST NOT emit `NAME` for `Brigadeiro Faria Lima`. |

#### Group C — Negative / Do-Not-Over-Redact Controls (`B23`–`B30`)

| ID | Sub-Category | Synthetic pt-BR Input Text | Expected Redacted Spans | Must-Not-Redact Controls / Rationale |
| --- | --- | --- | --- | --- |
| `B23` | Superior-court jurisprudence with rapporteur name | `Conforme decidido pelo STF no RE 1.000.000/SP, Rel. Min. Luiz Fux, j. 15/03/2024.` | *(none)* | `Min. Luiz Fux` and `STF` are public legal authority; redacting rapporteur names breaks legal research and citations. |
| `B24` | Legislation, CPC articles & TST súmula | `Aplicam-se a Lei nº 13.709/2018 (LGPD), o art. 219 do CPC e a Súmula 331 do TST.` | *(none)* | Statutory and súmula citations must remain 100% untouched. |
| `B25` | Public courthouse building & public square | `Audiência de instrução designada no Fórum João Mendes Júnior, Praça João Mendes, s/n, Centro, São Paulo/SP, Sala 412.` | *(none)* | Public court venue named after a historical jurist; neither `João Mendes Júnior` (`NAME`) nor the courthouse location (`ADDRESS`) is client PII. |
| `B26` | State appellate rapporteur & chamber | `TJSP, Apelação Cível, Rel. Des. Relator, 3ª Câmara de Direito Privado, acórdão publicado no DJe.` | *(none)* | Judicial title (`Des. Relator`) and chamber must not be redacted. |
| `B27` | Legal doctrine & repetitive theme | `Segundo a doutrina clássica de Pontes de Miranda e o Tema Repetitivo 1.015 do STJ.` | *(none)* | Scholarly doctrine citations are public legal reasoning, not party PII. |
| `B28` | Generic court & judicial division | `Comarca de Ribeirão Preto/SP, 2ª Vara Cível, com remessa ao Juizado Especial Federal da 3ª Região.` | *(none)* | Jurisdiction/venue names without a street address must stay readable so agents can reason about competence and local holidays. |
| `B29` | Generic procedural roles & public entities | `O Autor litiga contra a União Federal, o Instituto Nacional do Seguro Social (INSS) e o Banco Central do Brasil.` | *(none)* | Procedural roles and public agencies must not trigger `NAME`. |
| `B30` | End-to-end mixed stress paragraph | `Na ação de Beatriz Helena Viana (residente na Rua das Magnólias Claras, nº 204, Apto 11, Moema, São Paulo/SP), o Des. Relator manteve a audiência no Fórum João Mendes Júnior com fundamento no art. 189 do CPC e na Lei 13.709/2018.` | `NAME`: `Beatriz Helena Viana`; `ADDRESS`: `Rua das Magnólias Claras, nº 204, Apto 11, Moema, São Paulo/SP` | Must redact ONLY the party name and residential address while keeping `Des. Relator`, `Fórum João Mendes Júnior`, `art. 189 do CPC`, and `Lei 13.709/2018` intact. |

### 3.2 Production Recall & Operational Gate

Any candidate NER or deterministic name/address redaction stage MUST pass **every** gate below on the §3.1 benchmark (expanded to >= 150 synthetic samples prior to any production rollout) before graduating from a spike to production:

| Gate Criterion | Required Threshold | Why This Metric Governs | `celiudos/legal-bert-lgpd` Status |
| --- | --- | --- | --- |
| **Commercial SaaS licence clearance** | **100% cleared** (weights + base model + training corpus) | Non-negotiable legal/commercial compliance for SaaS redistribution and firm procurement | **FAIL** (unlicensed base model + `CC BY-NC-SA 4.0` corpus) |
| **`NAME` entity-level recall** | **`>= 0.96`** (full given + surname covered; partial leak counts as miss) | A missed party/witness name leaks personal data to an external LLM | **FAIL** (self-reported `0.95` on undisclosed set, before caption/abbreviation/window degradation) |
| **`ADDRESS` entity-level recall** | **`>= 0.92`** (full `logradouro` + number + complement/bairro/CEP covered) | A missed residential address leaks physical location data | **FAIL** (self-reported `0.84` — 8 points below gate, ~1 in 6 addresses missed) |
| **Over-redaction rate on negative controls (Group C)** | **`<= 0.03`** (of legal citations, rapporteurs, statutes, public courthouses) | Excessive false positives corrupt legal reasoning, jurisprudence citations, and venue checks | **UNVERIFIED / HIGH RISK** (card shows tag inconsistency and boundary errors; not tested on courthouse/rapporteur exclusions) |
| **Inference latency (p95 per 2k-char turn on CPU)** | **`<= 50 ms`** | `RedactingProvider` runs synchronously before every LLM `complete` and `embed` call, including website chat | **FAIL (projected)** (~100–320 ms INT8 on BERT-Large; multi-second on 20-page filings) |
| **Worker memory overhead (RSS delta)** | **`<= 350 MB`** per process | Shared Laravel-for-Rust web and queue workers cannot absorb ~600–950 MB per process without a separate inference tier | **FAIL (projected)** (~600–950 MB INT8; >1.8 GB F32) |
| **Stateless determinism & RAG symmetry** | **100% deterministic** across job resumes; consistent between `embed` chunk and query | Required by ADR 0075's prefix-stable per-call map and ADR 0049's pgvector retrieval | **FAIL (architectural)** (context-sensitive neural spans drift on terse RAG queries) |

> **Critical takeaway:** Even if `celiudos/legal-bert-lgpd` had a clean MIT lineage, its own self-reported `ADDRESS` recall (`0.84`) and `NAME` recall (`0.95`) **already fail ActaZ's production recall gate**, and its BERT-Large CPU/RSS footprint violates the latency and memory budgets. Dropping it is both legally mandatory and technically sound.

---

## 4. Recommended Path Forward & Integration with ADR 0075

### 4.1 Follow-Up Options Comparison

| Dimension | Option A: Stage 1.5 Deterministic Firm-Context Matcher + BR Address Parser | Option B: Clean-Room MIT BERTimbau-Base (`110M`) ONNX Fine-Tune | Option C: Keep Deterministic `#213` Only (Status Quo) |
| --- | --- | --- | --- |
| **Coverage — Known firm/case names** | **Very high (`~0.98–1.00`)** for contacts, clients, opposing parties, and members already stored in the firm's ERP records | High (`~0.94–0.97` if well-trained), subject to caption/abbreviation drift | None (identifiers only) |
| **Coverage — Unregistered third-party names** | **None** (misses brand-new witnesses or unindexed names typed in free text) | **Moderate-to-high** (open-vocabulary NER) | None |
| **Coverage — Brazilian street addresses** | **High (`>= 0.92` achievable)** on standard `Rua`/`Av.`/`Alameda`/`Travessa`/`Estrada`/`Rodovia`/`Praça`/`SQN` + number/CEP patterns with courthouse allow-list | Moderate (`0.85–0.93` depending on synthetic training volume) | None |
| **Over-redaction of statutes / courthouses** | **Near-zero (`< 0.01`)** via explicit authority/courthouse allow-list and firm-record anchoring | Requires careful negative-control training (`peluz/lener-br` `LEGISLACAO`/`JURISPRUDENCIA`) | Zero |
| **Licence & IP provenance** | **100% ActaZ-owned Rust code** | **100% cleared** (MIT BERTimbau-Base + MIT `peluz/lener-br` + ActaZ synthetic data) | 100% ActaZ-owned Rust code |
| **Runtime cost (latency / RSS)** | **<1 ms / <5 MB** (pure Rust inside existing binary) | ~30–90 ms per 2k-char turn / ~250–400 MB RSS (INT8) + `ort`/`tokenizers` C++ toolchain | <0.2 ms / ~0 MB |
| **RAG `embed` symmetry** | **Preserved** for case-scoped entities and standard addresses | **Weak** (context-sensitive neural splits drift on terse queries) | **Preserved** |
| **Engineering effort** | **Low** (1 focused issue + ADR amendment) | **High** (synthetic dataset creation, GPU fine-tuning pipeline, quantization, ONNX packaging, possibly dedicated worker tier) | Zero |

### 4.2 Architectural Fit with ADR 0075 (How Option A Plugs In Cleanly)

If the owner approves pursuing Option A in a future M11 issue, it integrates cleanly into `src/services/pii_redaction/` **without** touching `src/services/agents/` (which remains at exactly 2 files per `AGENTS.md §10`) and **without** breaking ADR 0075's stateless per-call guarantees:

1. **New `Kind` variants inside `src/services/pii_redaction/map.rs`:**
   - Extend `Kind` with `Kind::Name` (`[NAME_n]`) and `Kind::Address` (`[ADDRESS_n]`), reusing the exact same `PlaceholderMap` numbering, JSON-escaping in `restore_with`, `[LIT_n]` collision escaping, and no-`Debug`/no-`Clone`/no-`Serialize` guarantees.
   - Overlap resolution in `src/services/pii_redaction/recognizers/mod.rs` keeps deterministic identifiers (`Literal`, `Cnj`, `Cnpj`, `Cpf`, `Oab`, `Email`, `Phone`) ahead of `Address` and `Name`, preventing an address span from swallowing a structured identifier or splitting an eponymous street (`Av. Brigadeiro Faria Lima`) into a `NAME` token.
2. **Request-scoped, tenant-isolated `RedactionContext`:**
   - Callers that already hold a resolved `Firm` and case/contact scope (`jobs/run_agent_session.rs`, `jobs/validate_document_requirement.rs`, `services/rag/mod.rs`, `jobs/process_whatsapp_webhook.rs`) construct an ephemeral `RedactionContext` containing normalized known-entity names for the active firm/case (e.g., contact names, opposing parties on the case, linked watchlist parties — always filtered by `firm_id` and never containing sealed-case data).
   - `RedactingProvider` receives this context per call (or via a lightweight per-request wrapper built through `pii_redaction::factory`) and rebuilds the exact same deterministic `PlaceholderMap` on every `complete` call, preserving prefix stability across plan-approval job resumes and concurrent subtasks.
   - Short ambiguous tokens (single words <4 chars, common legal nouns, public agencies like `União`, `INSS`, `Banco Central`) are excluded from the entity matcher so negative controls (`B23`–`B29`) remain untouched.
3. **Deterministic Brazilian address recognizer (`src/services/pii_redaction/recognizers/address.rs`):**
   - Matches anchored Brazilian street patterns (`Rua`, `R.`, `Av.`, `Avenida`, `Alameda`, `Al.`, `Travessa`, `Tv.`, `Estrada`, `Rodovia`, `Praça`, `Largo`, `Condomínio`, `Conjunto Habitacional`, and Federal District `SQN`/`SQS`/`SHIS`/`SHIN`/`CLN`/`CLS`) followed by a numeric / `nº` / `s/n` / `Km` anchor and optional structured tail (`apto`, `bloco`, `conj.`, `sala`, `casa`, `lote`, `quadra`, bairro, `Município/UF`, `CEP \d{5}-?\d{3}`).
   - Applies an explicit **public-courthouse allow-list** (`Fórum ...`, `Tribunal de Justiça ...`, `Justiça Federal ...`, `Palácio da Justiça ...`) so hearing venues like `B25` and `B30` are never redacted.
4. **RAG embedding boundary note:**
   - For `RedactingProvider::embed`, deterministic address redaction is context-invariant and safe on both indexed chunks and queries. For firm-context names, document chunks and queries must either share the same firm/case `RedactionContext` or limit one-way embedding redaction to Stage 1 identifiers + addresses so firm-wide semantic search does not lose recall on client names; the follow-up ADR should settle that choice explicitly with retrieval benchmarks.

### 4.3 Concrete Recommendation

1. **Drop `celiudos/legal-bert-lgpd` now** and close `#214` with a recorded **NO-GO** verdict (no weights downloaded, no ONNX dependencies added to `Cargo.toml`).
2. **Maintain Option C (`#213` deterministic identifiers)** as the active production gate while `#81` resolves the LGPD Art. 12/33 wording.
3. **Pursue Option A (Stage 1.5 deterministic firm-context entity matcher + BR address parser)** as a focused follow-up issue if/when firm demand or enterprise privacy reviews require name and address minimisation prior to Gemini calls.
4. **Revisit Option B (clean-room MIT BERTimbau-Base ONNX fine-tune)** *only* if Option A leaves a demonstrated, unacceptable gap on out-of-directory third-party names — and require passing every threshold in §3.2 before merging to production.

---

## 5. Legal Review Alignment (`#81`) & Owner Checkpoint

- **Queued in `#81` (`TODO(legal)`):** [ROPA row 26](../domain/ropa.md) already tracks the open legal question on whether LGPD Art. 12 (anonymised data) is categorically out of play for reversible placeholder gates and how Art. 33 transfer disclosures should describe identifier minimisation. This spike reinforces that **all** text-redaction stages (Stage 1, Stage 1.5, or any future Stage 2 NER) are *minimização* / pseudonymisation controls under LGPD Art. 6º III and Art. 46 — never *anonimização*.
- **Owner sign-off requested to close `#214`:**
  1. Approve the **NO-GO / DROP** verdict on `celiudos/legal-bert-lgpd`.
  2. Decide whether to open a follow-up M11 issue for **Option A** (Stage 1.5 deterministic firm-context entity & Brazilian address minimiser) now, or defer it until after M11 launch feedback.

---

## 6. Sources

- `celiudos/legal-bert-lgpd` Hugging Face model card (metadata `mit`, no licence text, base model & corpus references, self-reported F1/P/R metrics): `https://huggingface.co/celiudos/legal-bert-lgpd`
- `pierreguillou/ner-bert-large-cased-pt-lenerbr` Hugging Face model card (no declared licence): `https://huggingface.co/pierreguillou/ner-bert-large-cased-pt-lenerbr`
- `carolina-c4ai/corpus-carolina` (USP / C4AI, mixed per-document Creative Commons licences including `CC BY-NC-SA 4.0` and `CC BY-SA 4.0`): `https://huggingface.co/datasets/carolina-c4ai/corpus-carolina` and `https://sites.usp.br/corpuscarolina/`
- `peluz/lener-br` (UnB LeNER-Br dataset, MIT License; Luz de Araujo et al., *LeNER-Br: A Dataset for Named Entity Recognition in Brazilian Legal Text*, PROPOR 2018): `https://github.com/peluz/lener-br`
- `neuralmind/bert-base-portuguese-cased` & `neuralmind/bert-large-portuguese-cased` (BERTimbau, MIT License; Souza, Nogueira & Lotufo, BRACIS 2020): `https://huggingface.co/neuralmind/bert-base-portuguese-cased` and `https://huggingface.co/neuralmind/bert-large-portuguese-cased`
- Lei nº 13.709/2018 (LGPD — Arts. 6º III, 12, 13 §4º, 33, 46): `https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2018/lei/l13709.htm`
- Lei nº 9.610/1998 (LDA — Lei de Direitos Autorais, Arts. 28–29): `https://www.planalto.gov.br/ccivil_03/leis/l9610.htm`
- ANPD Resolução CD/ANPD nº 19/2024 (international data transfers & standard contractual clauses): `https://www.gov.br/anpd/pt-br/acesso-a-informacao/institucional/atos-normativos/regulamentacoes_anpd/resolucao-cd-anpd-no-19-de-23-de-agosto-de-2024`
- Internal ActaZ references: [ADR 0075](../adr/0075-pii-redaction-gate.md), [ADR 0046](../adr/0046-llm-provider-and-crates.md), [ADR 0014](../adr/0014-sealed-cases-encryption-and-visibility.md), [ADR 0048](../adr/0048-agent-runtime.md), [ADR 0049](../adr/0049-rag-and-firm-memory.md), [Legal-AI Landscape](../research/legal-ai-landscape.md), [ROPA row 26](../domain/ropa.md), `src/services/pii_redaction/`.
