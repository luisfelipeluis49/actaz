# Legal-AI landscape, competitor comparison and court-filing research

Checked 2026-12-10. Condensed from a read-only research pass. Nothing was run from the third-party repositories and no secrets, databases or credentials were touched. Tracking issue: the "Research: external legal-AI resources and competitors" issue in milestone M8 (it holds the derived-issue checklist).

Confidence markers used below: **fetched** (read in full), **snippet** (seen only in search results), **repo** (from ActaZ docs), **unverified** (could not be confirmed, often HTTP 403).

This is an engineering reading of licences and rules, not legal advice. Legal questions go through the #81 round (AGENTS.md 6).

## 1. Summary and verdicts

| # | Item | Licence | Verdict | Derived issue |
|---|---|---|---|---|
| 1 | `celiudos/legal-bert-lgpd` (NER model) | MIT metadata; base model unlicensed & corpus has `CC BY-NC-SA` | **No-go / Drop** ([Spike 0214](../spikes/0214-ner-redaction-gate.md)) | #214 (spike — closed no-go) |
| 2 | `celsowm/modelos_peticoes` (391 templates) | None stated | Skip as data | none |
| 3 | STJ "Jurisprudência em Teses" dataset (Dvellame) | None; redistribution unverified | Inspiration; use the official STJ source | Legal-authority corpus |
| 4 | `anthropics/claude-for-legal` | Apache-2.0 | Adapt selected workflows, with attribution | Brazilian legal workflows |
| 5 | `emidio-trancoso/advocacia-aberta` | MIT code; data provenance unclear | Adapt the method; import official texts ourselves | Legal-authority corpus |
| 6 | `mazulo/leis-mcp` | MIT; corpus has OCR errors | Adapt: native Rust tools over our own corpus | Legislation lookup tools |
| 7 | `blader/humanizer` | MIT (English) | Inspiration: pt-BR lint that flags only | AI-writing checklist lint |
| 8 | `data-privacy-stack/presidio` | MIT | Adapt the design: Rust redaction gate | PII redaction gate |
| 9 | `rito` (open-source legal office system) | MIT | Inspiration / feature catalogue | several, see section 4 |
| 10 | N3 Wizards (filing vendor) | Commercial | Candidate partner, evaluated in the filing spike | Court-filing spike |
| 11 | Thomson Reuters Legal One | Commercial | Competitor analysis | see section 5 |

Skipped, no issue: importing `modelos_peticoes`, importing the Dvellame dataset, external hosted MCP servers for client data, unofficial WhatsApp clients, DataJud (non-commercial terms, ADR 0073).

## 2. ActaZ baseline relevant to this research

- **LLM boundary:** `src/services/agents/` (`mod.rs`, `gemini.rs`), ADR 0006 and ADR 0046. Gemini only, gated by a per-firm opt-in. ADR 0046 says sealed-case content and court credentials are never sent, and lists redaction/minimisation as a prerequisite that is not built yet.
- **Agent runtime:** `src/services/agent_runtime/`, ADR 0048 (registry), ADR 0050 (plan approval), ADR 0051 (audit and citation logging). Agents never compute or modify deadlines (AGENTS.md 5.5, ADR 0011).
- **RAG:** `src/services/rag/`, ADR 0049 (pgvector, 1536 dimensions). Indexes only the firm's own material (Vault, unsealed cases, publications, approved firm memory). No external legal corpus exists.
- **Templates:** ADR 0066, in-house starter content in `src/services/document_templates/starter.rs`, marked "modelo inicial: revisar antes do uso".
- **Masking helpers (display only, not LLM gates):** `src/support/br_documents.rs` (CPF check digits), `src/support/oab.rs`, `src/support/cnj.rs`.
- **Not found:** any MCP client, any legislation or súmula corpus, any LexML/Planalto integration, any ML crate (`ort`, `candle`, `tokenizers`), any general PII redaction on prompts or embeddings. The only redaction is for sealed cases (`src/http/handlers/law/agents.rs`).
- **Publications:** DJEN by OAB and by CNJ number only (ADR 0013, spike 0007). **Monitoring:** Judit behind a `ProcessDataSource` trait, only the CNJ number is sent, no DataJud and no scraping (ADR 0073).

## 3. Resource-by-resource findings

### 3.1 `celiudos/legal-bert-lgpd` (spike completed: no-go / drop)

- BERT (about 0.3B parameters, safetensors F32, about 1.34 GB) for NER of personal data in Brazilian legal text. Base model `pierreguillou/ner-bert-large-cased-pt-lenerbr`; training corpus listed as `carolina-c4ai/corpus-carolina`. Labels: NAME, DATE, ADDRESS, CPF, PHONE, EMAIL, MONEY, ZIPCODE (the usage example uses different tag names, which is inconsistent).
- Licence: Hugging Face metadata `mit`, no licence text on the card. **Audited in [Spike 0214](../spikes/0214-ner-redaction-gate.md): NOT CLEARED.** The direct base checkpoint has no declared licence (default all rights reserved) and `carolina-c4ai/corpus-carolina` carries mixed per-document `CC BY-NC-SA 4.0` non-commercial restrictions without documented exclusion.
- Maturity: about 112k downloads last month, last modified 2026-03-31, no hosted inference. Self-reported F1: CPF 0.99, NAME 0.95, ADDRESS 0.82 (recall 0.84, below ActaZ's 0.92 gate) on an unknown test set. Example output shows boundary errors.
- Integration: ONNX export with `ort` plus `tokenizers` (WordPiece) was halted at the licence stop gate in Spike 0214; a 334M BERT-Large checkpoint also carries a ~600–950 MB per-worker RSS budget and breaks `RedactingProvider`'s stateless per-call ergonomics.
- Risks: pseudonymised data is still personal data (LGPD art. 12), so art. 33 transfer rules still apply. Recall on names and addresses is the metric that matters, because a miss leaks to the provider. Not validated on court filings.
- Verdict: **NO-GO / DROP `celiudos/legal-bert-lgpd` pre-trained weights** (see [Spike 0214](../spikes/0214-ner-redaction-gate.md)). Keep `#213` deterministic minimisation as baseline; evaluate a deterministic Stage 1.5 firm-context matcher or clean-room MIT BERTimbau-Base fine-tune only if needed. Not marketed as an "anonymizer".

### 3.2 `celsowm/modelos_peticoes` (skip as data)

- 391 rows (`titulo`, `conteudo` up to about 96k characters, `fonte`). Every `fonte` points to a commercial legal publisher (direitonet.com.br); the HTML was converted to Markdown. No licence on the card and no statement that copying was permitted, so treat as all rights reserved.
- Placeholder templates may embed outdated procedural rules.
- Verdict: do not ingest. Write our own starter templates (ADR 0066) reviewed by a lawyer, or let each firm import its own.

### 3.3 STJ "Jurisprudência em Teses" dataset, Dvellame (inspiration)

- 3,299 teses and 19,460 precedent fragments in Parquet, extracted from the author's local application database (editions 1 to 262). No licence; the card says redistribution rights "não foi verificada e não é declarada". Not an official STJ publication. Card lists extraction errors and possible outdated data.
- Court decisions are not copyright-protected (Lei 9.610 art. 8, IV), but a third-party compilation can be. A local snapshot does not reflect later teses or cancellations.
- Verdict: do not ingest. Use only to test a schema (`teses`, `precedentes`) and an embedding pipeline in development. Source text from the official STJ publication after a terms check.

### 3.4 Presidio and the "data-privacy-stack" copy (adapt the design)

- The `data-privacy-stack/presidio` repository is **not a GitHub fork** and its tree is **byte-identical** to `microsoft/presidio` at commit `b8b8a41f943e05f773db78de16f83c4589186c2d` (2026-12-07). The claim of custom CPF/OAB recognizers is not supported: neither tree has CPF or OAB recognizers (only an IBAN pattern for BR).
- Presidio itself: Python, MIT, about 12.3k stars. Recognizers combine NER, regex, checksums and context words. Defaults are English-centric.
- Verdict: do not adopt as-is. Build a Rust pre-provider gate with deterministic CPF, CNPJ, OAB and CNJ recognizers reusing our validators, and treat Presidio as the design reference. Presidio and an open-source competitor's reversible tokenizer are the design references.
- Risks: false negatives leak personal data; false positives can break answers (for example masking a case number a tool needs). Sealed cases must still be excluded entirely, not merely redacted.

### 3.5 `blader/humanizer` (inspiration)

- Agent skill that rewrites AI prose to read as human; checks 26 patterns derived from Wikipedia's "Signs of AI writing". MIT, English only. The "16 out of 16" blind-test claim is the author's own.
- Concern: a tool whose purpose is making AI-drafted filings look human can conflict with the lawyer's duty to supervise and disclose AI use.
- Verdict: adopt the checklist idea only, as a pt-BR lint that flags telltale patterns and never rewrites silently. The lawyer stays the author.

### 3.6 `anthropics/claude-for-legal` (adapt, selectively)

- Plugins, skills and prompts for legal work. Apache-2.0, markdown and JSON only, no dataset. Connectors (Westlaw, CourtListener, Ironclad, and others) are US-centric and some need paid subscriptions. Content assumes common-law practice.
- Apache-2.0 allows copying with attribution (keep the licence and NOTICE; no trademark grant). Do not run the Claude Code plugin mechanism inside the product.
- Candidate Brazilian workflows: contract playbook review (ADR 0066), LGPD DSAR response draft (ADR 0063), publication/docket summary (ADR 0013/0016; deadlines stay deterministic), renewal tracker (ADR 0067), hearing-prep brief from case documents (RAG, ADR 0049).
- Risks: US-law assumptions need a rewrite and a lawyer's review; prompt drift if copied without versioning. Outputs stay drafts for attorney review (AGENTS.md 5.6).

### 3.7 `emidio-trancoso/advocacia-aberta` (adapt the method)

- pt-BR legal toolkit for AI agents: ten protocols (organize case, search sources, draft, review) over a local "Vade Mecum" base; hosted MCP endpoint run by a third party since 2026-07-30. Claimed data: 273 legislation sets (22,180 provisions), 1,475 súmulas, 3,508 teses, 1,462 STJ repetitive themes, 1,470 STF repercussion themes, 11,567 STF Informativo summaries, 11,133 STJ decisions (summary and thesis).
- Freshness: "working snapshots". The latest commit is a weekly source check that counts records with conditional GET; the commit message says it does **not** detect changes to enunciado text.
- Licence: MIT for the authors' material. The page says the legal texts keep their own status and terms, so the bundled data is not cleared by the MIT notice. 117 stars, single author, young.
- Worth copying: protocol-per-task design, cited outputs, and a hand-judged evaluation set (89 queries).
- Risks: stale or hallucinated citations, thesis text mismatched to the case, data licensing, and the hosted MCP endpoint, which would send client data to a third-party processor outside ADR 0046 controls and LGPD art. 33 review. Never send client data there.
- Verdict: reuse the method; import súmulas and teses ourselves from official sources into a read-only authority source with provenance columns.

### 3.8 `mazulo/leis-mcp` (adapt, re-implement natively)

- Python MCP server (MIT, 80 stars) for federal, state and municipal norms with 40+ aliases. Tools: `buscar_norma`, `ler_artigo` (paragraph, inciso, alinea, citation string, warnings), `buscar_texto`, `listar_normas`.
- Corpus `ctresb/leis` converts official norms to Markdown; its README admits OCR conversion errors the server does not correct. Vigência is checked live only for federal norms (7-day cache); the index is rebuilt weekly and pinned to a commit with hash checks. Corpus licence unverified.
- ActaZ has no MCP client; a Python sidecar adds a process and a trust boundary.
- Verdict: re-implement the tool shape natively in Rust over an ActaZ-owned, versioned corpus (Planalto/LexML, with source URL, content hash, fetched_at). Show the retrieval date in every citation; queries carry norm names only, never client facts.

### 3.9 Cross-cutting rules

- Every legal citation in agent output needs a corpus row or URL and a retrieval date. Anything unverifiable is shown as "não verificado".
- Outputs are drafts; a lawyer is accountable (OAB). Plan approval (ADR 0050) stays for anything written or filed.
- No sealed-case text to any external tool or hosted MCP. A hosted endpoint needs a processor review under ADR 0046 before any client data flows.

## 4. Rito comparison

Rito (`matheusmongarde/rito`) is a free, MIT-licensed, self-hosted legal office system (Node.js, PostgreSQL with row-level security, React). It was created on 2026-12-10 after a 48-hour public challenge, with 32 stars and about 20k lines of JavaScript. Its claims are self-reported and it is one day old, so it is a feature catalogue and reference design, not a dependency. ActaZ is about 110k lines of Rust with 73 ADRs.

### 4.1 What Rito has that ActaZ lacks (ranked)

1. **DJEN client-name monitoring** (party name, minimum 5 characters, requires a date range; high urgency when the client is the passive party). ActaZ queries by OAB and CNJ number only. Verify the DJEN API supports it; DJEN terms are still under review (#81). Derived: publication monitoring by party name.
2. **PJe MNI 2.2.2 `consultarProcesso`** read-only client with the lawyer's own credential. Needs credential custody and terms review; reading the inteiro teor may count as ciência (art. 20) and open a deadline, so avoid that side effect (check ADR 0020). Folded into the court-filing spike as a monitoring-source candidate.
3. **Local collector for A3 USB tokens** (Windows script bridge, key never leaves the token). Windows only; its own authors say the real A3 test is pending. Compared in the spike's certificate-custody options.
4. **Offline legislation index with citation check.** Derived: legislation lookup tools.
5. **"O que a lei diz" per-act explanation** with a guard that discards any number, article or date not in the facts. Derived: plain-language explanations with a numeric-fact guard.
6. **Automatic client update over WhatsApp** (modes automatic/review/off; lawyer review; SAIR cancels; daily cap). ActaZ has the assistant (ADR 0060) but not per-act notifications. Rules worth copying: no notifications for historical backfill on the first sync; notify only when the client is active, authorised and the case is not sealed.
7. **Local Ollama provider** per firm. Not scheduled.
8. **Reversible PII tokenization** before a cloud LLM call (`[CPF_1]` style, detokenized on return). Derived: PII redaction gate.
9. **Personal API tokens** with scopes and expiry, and 10. **signed outbound webhooks** (HMAC with a 5-minute timestamp window, SSRF guard, no redirects, retry schedule, redelivery). Derived: public API issue.
11. **Encrypted backup with a tested restore**, and a **boot check that refuses to start if the DB role can bypass row-level isolation**. Derived: hardening review.
12. **Ranked urgency feed ("Radar")** and 13. Meta Lead Ads capture. Not scheduled.

### 4.2 Both do it, ActaZ is better

- **Movement monitoring:** Rito uses DataJud whose terms say "uso legal e não comercial"; ActaZ uses a commercial aggregator behind a trait (ADR 0073). Do not borrow the DataJud adapter.
- **WhatsApp:** Rito defaults to unofficial clients that can get a number banned; ActaZ uses the Cloud API (ADR 0057).
- **AI providers:** Rito includes experimental bridges that use consumer subscriptions of vendors; do not borrow them. A local-first provider is the only idea worth keeping.
- **Deadlines:** a simple per-tribunal calendar table versus ActaZ's deterministic engine with channels, backward counting and time zones (ADR 0011, 0018). Keep the per-row source URL and "conferido em" habit (ActaZ already has it).
- **Payments, signatures, governance, finance depth, sealed cases:** ActaZ is clearly ahead (ADR 0034/0042, 0068, 0062/0064/0065, 0035-0045, 0014/0017). Rito has no signature or ledger.
- **Secrets:** Rito binds ciphertext to firm and secret type with AAD, so a copied ciphertext does not open in another tenant. ActaZ should verify it does the same (not verified).

### 4.3 Licence implications

Rito is MIT; ActaZ is currently "All rights reserved". Ideas and behaviour are free to reimplement; copying code needs the MIT notice kept (and a JavaScript-to-Rust port is still a derived work). Do not copy the Apache-2.0 chat-bridge port, the DataJud client or the unofficial WhatsApp code. Facts (calendars, legislation, CNJ data) come from the primary source with a check date. The code licence of a third-party client does not override API terms. Recommendation: borrow ideas, write fresh Rust, and add a notice if anything is copied verbatim.

## 5. Legal One comparison

Source: the vendor product page (fetched). Plan names differ between its plan section (Essential/Advanced/Exclusive) and its FAQ (Starter/Advanced/Premium); ask the vendor for the current matrix.

**Gaps in ActaZ (or partial):**

1. Court filing: "Peticionamento Inteligente" add-on with a filing queue, unitary or batch filing in launch courts, audit trail, and the receipt auto-attached to the case GED. ActaZ records filings by hand (ADR 0015). Derived: court-filing spike and assisted filing.
2. Name/term monitoring in the diaries. Derived: publication monitoring by party name.
3. Case distribution panel ("roleta"). ActaZ distributes CRM leads only (ADR 0029). Not scheduled.
4. Public API portal. Derived: public API issue.
5. Scheduled report sending. Derived: scheduled report delivery.
6. Client AI summaries (Conecta). Derived: plain-language explanations.
7. Custom workflow builder and forms; Kanban per case. Not scheduled.
8. Certified security attestation (SOC 1 Type II). ActaZ has none recorded.

**Where ActaZ is stronger:** deterministic, statute-cited deadlines (Legal One offers AI deadline suggestion in its top tier); sealed cases with break-glass and view logs (ADR 0014, 0017, 0064); human-in-the-loop agents with full logging (ADR 0048, 0050, 0051); two-person filing check (ADR 0015); hash-pinned e-signature (ADR 0068); tax estimates, legal calculators, jurimetrics, LGPD requests; CRM funnel with conflict check and proposal engine; process monitoring that never creates deadlines. Legal One lists reconciliation too, so finance is parity. The page mentions no mobile app and no CRM.

## 6. Court-filing (protocolo) findings

Owner request: use bots (RPA) to file petitions in the courts. Decision: do not reject RPA, but gate it behind a spike, and build assisted filing now.

### 6.1 Official interfaces

| System | Finding | Usable by private software to file? |
|---|---|---|
| PJe (MNI) | MNI is the national interoperability standard; current version, operations and third-party credentials are unverified (snippet) | Unverified |
| PDPJ-Br / Jus.br | Res. CNJ 335/2020 (amended by 624/2025): structuring services offered as APIs for courts to integrate; initial petitioning on Jus.br announced 2025. Developer docs returned HTTP 403 | Court-side APIs confirmed; third-party access not confirmed |
| e-SAJ (TJSP) | Browser flow with a local signer (Web Signer), certificate or CPF and password (snippet) | No lawyer API found |
| eproc | Password or certificate plus 2FA (TOTP) in the TJSP and TJPR manuals (snippet) | No public filing API found |
| Projudi, STF, STJ | Not researched | Unknown |

**Lei 11.419/2006 (fetched):** electronic petitioning requires prior credentialing with the Judiciary and in-person identification (art. 2); a signature is an ICP-Brasil digital signature or a registration with the Judiciary (art. 1, para. 2, III); the sender gets an electronic protocol (art. 3); filings until 24h of the last day are timely, and if the system is down the deadline moves to the next business day (art. 10).

Summary: no filing API for private firms was confirmed for any system. The official route is court-side PDPJ-Br/MNI integration, probably with per-tribunal accreditation. Every portal needs a lawyer login (certificate or password, often 2FA) and a local signer.

### 6.2 Rules on automated access

- No general CNJ ban on robots found; measures are per court (snippets): CAPTCHA to separate humans from robots (TJPB), TRT-6 rules against volume or frequency of queries that harm availability and robots that use lawyers' credentials, TRT-4 blocking above about 1,500 third-party process queries in 30 days.
- A 2022 ConJur report says the CNJ intended APIs so firms stop using robots on court sites, "sob risco de serem banidos". Not confirmed as in force.
- DJEN public API: abuse is blocked (20 requests per IP per window, evading limits counts as abuse). DataJud terms v1.2: non-commercial, no third-party personal data (repo spike 0007).
- Solving a court CAPTCHA is out of bounds for ActaZ.
- Implication: a browser RPA that files through the lawyer's login is exactly the pattern courts are trying to block.

### 6.3 Certificate custody

- **A1 (.pfx plus PIN):** can be copied; whoever holds file and PIN can act as the lawyer (OAB-SP and OAB-MT guidance, snippets).
- **A3 (token, smartcard or cloud HSM):** key never leaves the device or HSM; cloud A3 with per-signature phone approval keeps sole control. ADR 0056 prefers cloud A3 via CSC `signHash` and rejects holding a lawyer's personal certificate in a multi-tenant cloud.
- Market practice differs: Projuris PeticionaMais keeps certificates in the cloud; Projuris ADV uses an A1 on the computer; some aggregators accept A1 uploads (snippets). Whether the OAB accepts cloud custody was not verified; the exact ethics clause and the current petitioning provimento were not read.

### 6.4 Market

| Player | What it does | Method |
|---|---|---|
| N3 Wizards | Batch e-filing, case queries, custom automation; PJe, eproc, eSAJ, Projudi, Themis, Jus.br; says it offers APIs (docs not found); credentials in an audited vault; no prices published (fetched) | RPA inferred, not confirmed |
| Projuris (Peticiona, PeticionaMais, ADV) | Automated filing, adapts to each court's format (snippet) | A1 on desktop or cloud-held certificate |
| Intelligenti | Receives documents and files via RPA (snippet) | RPA |
| Legal One | Peticionamento Inteligente add-on, 1,500 credits in the top tier | Vendor-managed, not stated |

N3 is a candidate partner only if filing goes through official channels, it passes the five-clause sub-processor check from `docs/domain/stf-aggregators.md`, and the lawyer, not the vendor, holds the signature one act at a time. Its public material does not state its access method.

### 6.5 Decision

- **Spike** (court-filing spike issue): per-system matrix, sandbox-only proof of concept (never production), certificate custody options (cloud A3 per act, A1 in HSM/KMS, local agent), partner option, read-only MNI `consultarProcesso` as a monitoring source, and an ADR "Court filing automation" with go/no-go per system. The ADR must state the conditions under which browser automation is acceptable (court rules allow it, lawyer's own credentials, human confirmation per act, rate limits, audit), because it revisits the no-scraping stance in ADR 0073.
- **Assisted filing** (feature issue, buildable now): petition package, human confirmation, protocol receipt recorded as a filing proof (#29, Vault), a `CourtFiler` trait with a `FakeFiler`. Agents never sign or submit without explicit per-act human confirmation (AGENTS.md 5.6).

## 7. Not verified, to re-check manually

- docs.pdpj.jus.br, the PJe wiki and CNJ Res. 185/2013 and 335/2020 texts (HTTP 403, 404 or timeouts). The MP 2.200-2 exclusive-key-control citation is not verified.
- Current MNI version, its operations, and whether third parties can obtain credentials.
- Projudi, STF and STJ filing; the OAB ethics clause and petitioning provimento; Astrea, Digesto and similar vendors.
- Licences of the `legal-bert-lgpd` base model and corpus (**resolved in [Spike 0214](../spikes/0214-ner-redaction-gate.md): not cleared, no-go**), and of the `ctresb/leis` corpus.
- Whether ActaZ already binds secret ciphertexts to tenant and column, and what backup/restore coverage exists.
- Several court rules above come from search snippets or a 2022 article, not current text.

## 8. Sources

- Lei 11.419/2006: https://www.planalto.gov.br/ccivil_03/_ato2004-2006/2006/lei/l11419.htm
- Legal One Firm: https://www.thomsonreuters.com.br/pt/produtos/legal-one-firm.html
- N3 Wizards: https://www.n3wizards.com/
- ConJur on CNJ APIs (2022-07-03): https://www.conjur.com.br/2022-jul-03/sistemas-processuais-unificados-setembro-juiz//?print=1
- CNJ on PDPJ-Br petitioning (snippet; fetch blocked): https://www.cnj.jus.br/tribunais-ja-podem-integrar-peticionamento-inicial-ao-jus-br/
- TJSP petitioning manuals (snippet): https://www.tjsp.jus.br/Download/PeticionamentoEletronico/
- OAB-SP good practices (snippet): https://jornaldaadvocacia.oabsp.org.br/wp-content/uploads/2023/04/cartilha-boas-praticas-virtuais-oab-sp.pdf
- Projuris certificate article (snippet): https://www.projuris.com.br/blog/certificado-digital/
- Hugging Face and GitHub API metadata for `celiudos/legal-bert-lgpd`, `celsowm/modelos_peticoes`, the Dvellame teses dataset, `microsoft/presidio`, `data-privacy-stack/presidio`, `blader/humanizer`, `anthropics/claude-for-legal`, `emidio-trancoso/advocacia-aberta`, `mazulo/leis-mcp` and `matheusmongarde/rito`, read 2026-12-10.
- Repository: ADR 0006, 0011, 0013, 0014, 0015, 0020, 0046, 0048-0051, 0056, 0057, 0060, 0063, 0066, 0068, 0073; spikes 0007 and 0092; `docs/domain/stf-aggregators.md`, `docs/domain/deadline-workflow.md`.
