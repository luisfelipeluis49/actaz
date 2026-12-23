# ActaZ Roadmap

The live source is issue [#77](https://github.com/luisfelipeluis49/actaz/issues/77) and the GitHub milestones; this file is a summary. Milestones **M0–M9 and M11** are complete; **M10 (Courts & Filing Automation)** is in progress (#457).

## M0 — Foundation + Website
- Repository, `AGENTS.md`, ADRs, CI/CD, and Laravel Cloud deploy guide
- Multi-tenant `Firm` model & isolation middleware/tests
- Two-tier RBAC (`profiles`, `permissions`, `firm_user`) & admin user/profile assignment UI
- Append-only `activity_log`
- Core skeleton models (`Contact`, `LegalCase`, `Task`, `Deadline`) & service traits (`agents`, `whatsapp`)
- Authenticated `pt-BR` ERP shell with empty-state pages for all modules
- Institutional Website for Gammaro & Gonçalves from Figma *(blocked in initial session pending Figma MCP connection)*

## M1 — Core Law
- Judicial & extrajudicial case dossier CRUD
- Deterministic procedural (Art. 219 CPC) & substantive deadline engine + court holiday calendar
- Shared Agenda & Tasks board
- Triage → assignment → double-check with mandatory filing proof
- Hearings, expert examinations (*perícias*), sealed-case protection (Art. 189 CPC), stagnation alerts
- Spikes: DJEN/DJE/Domicílio Judicial Eletrônico capture, court holiday data sources

## M2 — CRM & Capture
- Leads & Clients registry, Funnel Kanban, Proposals, Loss reasons
- Multichannel capture (Website form, Website chatbot, WhatsApp, Client Portal)
- Automatic lead distribution & durable-workflow follow-ups
- Interaction logs & conversion reports

## M3 — Finance & Billing
- Case-linked fees (contracted, court-assessed, succumbing), timesheets, expenses & reimbursements
- Consolidated invoicing queues, Boleto & PIX integration with automatic write-off
- AP/AR, cash flow & delinquency, bank reconciliation, bookkeeping (Art. 1.179 Civil Code)

## M4 — Agents & Vault
- LLM agent runtime, plan review/edit/approve workflows, model routing, full auditability & citations
- RAG + firm memory (`pgvector`), external connectors (Microsoft, DMS)
- Vault, Legal Calculators, Client Portal AI document validation

## M5 — Channels
- WhatsApp Cloud API AI assistant (registered client case tracking + unknown FAQ/lead capture)
- Full Client Portal (case tracking, deadlines, document uploads)
- Multi-tenant institutional website theming

## M6 — Analytics & Compliance
- Full GED lifecycle (Law 12.682/2012, Decree 10.278/2020) + templates/clause library + versioning
- Electronic signatures & ICP-Brasil A1/A3 integration
- LGPD export/delete workflows & retention automation
- Executive KPIs, Jurimetrics & Win-rate analytics, Public data monitoring, Taxes

## M7 — Platform Upgrade & Hardening *(complete 2026-12-19)*
Issues: #205 laravel-rust 0.3.0, #146 npm advisories, #213 PII redaction gate, #174 indexed contact matching (#346), #177 durable site assets, #223 hardening review, #227 restore drill, #228 WhatsApp blind index & `auth.login` metadata (#347), #229 durable storage for proofs and receipts (#345).
Done 2026-12-17/19 (codebase optimization): Cranelift + kache dev builds (#323), test seeding once per DB slot, style conformance (#231, #341: files ≤500, functions ≤40 lines, nesting ≤3), foreign-key indexes (#339), Claude Code review/check harness (#344).

## M8 — Design System & New UI *(complete 2026-12-19)*
Issues (closed in #348): #206 liquid-glass epic, #207 tokens/dark mode/primitives, #208 app shell, #95 responsive sidebar, #209 full 153-file ERP/CRM/Portal migration (0 ERP/CRM/Portal/Layout entries left in `.stylus-baseline.json`), #133 axe WCAG 2.1/2.2 AA E2E verification.

## M9 — Website, Communications & Integrations *(complete 2026-12-19)*
Issues: #101 notifications & encrypted `mail_outbox` (#350), #175 WhatsApp `pt_BR` Utility templates, opt-in & hardened Vault media (#351), #221 public API v1 PATs & signed outbound webhooks (#352), #210 ActaZ pt-BR marketing website, SEO & OG assets (#353, #356), #176 portal `mail_outbox` & scanner-safe login hardening (#354), #222 scheduled management reports by e-mail (#355). Verified end-to-end in real Chrome with Playwright + `axe-core` WCAG 2.1/2.2 AA (100/100 checks, 0 violations, 0 horizontal overflow at 1280px and 390px). Live external social-debugger checks remain a post-deploy verification item in `docs/design/website.md`.

## M10 — Courts & Filing Automation *(automatic filing off for every court — #457)*
- **Working today:** #211 filing spike & ADR 0079 (#358), #198 case polo & Jurimetria split (#364), #204 sealed-case monitoring admin opt-in (#365), #212 assisted filing packages, pre-flight checklist, per-act human confirmation, two-person double-check & Vault/FilingProof receipt capture (#366), #217 DJEN party-name & custom-term watchlists (#367), #102 expanded court calendars & municipal holidays (#368), and the encrypted A1 Certificate Custody Vault, rate limiter & append-only usage audit from #359.
- **Not live / not built yet:**
  - **PJe MNI 2.2.2 automated filing (#436, open points in #457):** official CNJ MNI 2.2.2 SOAP builder/parser, in-memory SHA-256-verified Vault document loading, HTTPS transport (TLS on, redirects off, timeouts, response size cap), ICP-Brasil A1 mTLS & detached CMS signing via `src/services/certificates/` (#439), audited endpoint table, and per-court homologation checklist (`docs/domain/pje-mni-homologation.md`) are built and tested against local mocks. Kept **off by default** and never offered on the page until each target court passes manual homologation and is enabled.
  - **Controlled browser RPA (`pje_browser`):** not built and never offered.
  - **Cloud A3 `signHash` (BirdID / VIDaaS / SafeID):** not available yet (requires a provider integrator account).
  - **e-SAJ & eproc (#363), Projudi (#360), local desktop signer (#361):** not built.

## M11 — Legal AI *(complete 2026-12-20)*
Issues: #214 NER redaction gate spike (`docs/spikes/0214-ner-redaction-gate.md`, no-go on `legal-bert-lgpd`, #371), #215 STF/STJ legal-authority corpus, provenance, refresh job & agent citations (#372, #377), #216 versioned federal legislation corpus, OCR quality gate & `buscar_norma`/`ler_artigo` tools (#373, #377), #219 deterministic pt-BR AI-writing checklist lint (#374), #218 3 Brazilian legal workflows adapted from `claude-for-legal` with Apache-2.0 attribution, rollout gate & mandatory plan approval (#375), #220 plain-language case-act explanations for clients with hardened numeric-fact guard & lawyer approval (#376), #224 research tracker (all 13 derived issues checked off and closed). Verified end-to-end in real Chrome with Playwright + `axe-core` WCAG 2.1/2.2 AA (54/54 checks, 0 violations, 0 horizontal overflow at 1280px and 390px, light & dark).

## Ready for real use *(in progress)*
Work after M11 that turns the finished modules into something a firm can rely on.
- **Done:** #437 billing reminders are sent, #438 the two empty finance pages, #430 city holidays in deadlines created from a publication, #440 PDF module, #455 certificate reader, #439 NFS-e through the national system and São Paulo - SP (tested against local fakes and the official schemas only).
- **Before the first real note:** #459. The server refuses production notes until then.
- **Before the first court is switched on:** #457.
- **Before customers rely on PDF files:** #467, blood-pdf replaces lambda-pdf; AWS is not used (the Lambda version from #452 was removed).
- **Also open:** #450 production configuration warnings, #428 local tests with `public/build`, #466 splitting the app into several crates for faster builds.
