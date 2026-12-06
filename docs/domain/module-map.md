# ActaZ Module Map

## 1. Institutional Website (`site`)
- Public firm pages (driven by Figma design, multi-tenant by host/domain)
- Contact form (`website_form` lead capture + privacy acknowledgment + separate opt-ins + honeypot + rate limit)
- In-browser Transformers.js chatbot (`website_chatbot` FAQ + initial triage)
- Links to ERP login (`/login`), Client Portal (`/portal`), and WhatsApp (`wa.me`)
- Privacy Policy & Cookie Notice (LGPD)
- SEO: Inertia SSR, meta/OG tags, JSON-LD (`LegalService` / `Attorney`), `sitemap.xml`, `robots.txt`

## 2. ERP – CRM (`crm`)
- **Conversion reports** (admin-only, rule 15): [live opportunities combined with retained funnel aggregates, by creation month, practice area, loss reason, responsible lawyer and channel](../adr/0033-crm-conversion-reports.md). Page `/erp/crm/relatorios`.
- **Retention and erasure**: [CRM schedule, conflict records and anonymized funnel totals](retention.md#crm-contacts-and-conflict-records) ([ADR 0030](../adr/0030-crm-retention-and-erasure.md)).
- **Agenda & Tasks** (shared board across CRM / Law / ADM; see `docs/domain/agenda.md`)
- **Conflict screening**: [opportunity opposing parties, firm-scoped checks before conversion, and immutable lawyer clearances](../adr/0025-crm-conflict-check.md).
- **Customer-Service Funnel**: [Kanban board of opportunities with firm-defined stages and structured loss reasons](../adr/0023-crm-opportunities-and-funnel.md), [Versioned proposals, fee calculator, firm templates and seccional minimums](../adr/0027-crm-proposals-and-fee-engine.md)
- **Clients & Leads**: [registry and consent history](../adr/0021-crm-intake-and-consent.md), [Follow-ups](../adr/0024-crm-follow-ups.md) (up to three internal reminders per new lead, D+2/D+7/D+15, swept hourly; nothing sent to the lead), [Interaction logs](../adr/0022-crm-interaction-logs.md), [Duplicate intake and staff merge](../adr/0031-crm-contact-deduplication.md)
- **Multichannel Capture**: WhatsApp AI Assistant, Website Chatbot, Website Contact Form, Client Portal (document upload validation)
- **Supervised members**: [named supervising lawyers and opportunity assistants](../adr/0032-crm-supervised-members.md), with scoped triage, interaction, follow-up, and open-stage permissions.
- **Initial Triage & Lead Distribution**: Name, Email, Subject, Description; optional subject area and administrator-enabled assignment by member practice area and open-opportunity workload ([ADR 0029](../adr/0029-crm-lead-distribution.md))
- **Contracts & Documents** ([ADR 0028](../adr/0028-crm-intake-checklists.md)): firm templates, opportunity intake checklists, and advisory warnings for required pending items. Contract generation, document storage, and e-signature follow the Vault (#59, M4).

## 3. ERP – Law / Jurídico (`law`)
- **Agenda & Tasks** (shared board)
- **Cases & Deadlines**: judicial/extrajudicial dossier; automated capture from DJEN, state DJEs, Domicílio Judicial Eletrônico; sealed cases (`segredo de justiça`, Art. 189 CPC); deterministic procedural (Art. 219 CPC) and substantive deadline engine; triage → assignment → double-check with mandatory filing proof; hearings & expert examinations (*perícias*); stagnation alerts
- **Contracts & Documents (GED)**: full lifecycle (request → draft → review → approval → signature → archive → retention → disposal) per Law 12.682/2012, Decree 10.278/2020, LGPD; templates & clause libraries; versioning & audit trail; ICP-Brasil A1/A3 & electronic signatures; expiration/obligation alerts
- **Vault** ([ADR 0047](../adr/0047-vault.md)): firm-scoped document upload, encrypted private storage, case/contact links, access logging, retention-aware soft deletion, and filing-proof storage and migration
- **Timesheets** ([ADR 0036](../adr/0036-timesheets-with-rate-masking.md)): firm-scoped encrypted time entries, member day limits, approval snapshots, optional client-rate masking, masked client report exports, and invoice-driven `faturado` transitions.
- **Finances & Billing**: [case-linked fee agreements, title-level recognition and sucumbência splits, reciprocal awards and destaque requests](../adr/0045-case-linked-fees-and-sucumbencia.md), timesheets (with optional rate masking), [case expenses, private encrypted receipts, client reimbursement titles with per-expense settlement allocations, and opposing-party receipts split between firm and client funds](../adr/0041-case-expenses-and-reimbursements.md), client-fund fee retention may cite a case agreement's encrypted retention clause, [consolidated invoicing queues, invoice tax withholding and receivable titles](../adr/0039-consolidated-invoicing.md), boleto & PIX with automatic write-off
- **LLM Agents**: scheduled work, parallel specialized agents, multimodal input, plan review/edit/approve, automatic model routing, full auditability & citations, [RAG + firm memory](../adr/0049-rag-and-firm-memory.md) (`src/services/rag/`, `/erp/juridico/memoria`), external connectors (Microsoft, DMS)
- **Vault**, **Legal Calculators**, **Public Data Extraction / Monitoring**, **Analytics & Jurimetrics**, **Taxes**

## 4. ERP – ADM / Administrativo (`adm`)
- **Agenda & Tasks** (shared board)
- **Finances**: [firm-scoped accounts, append-only ledger, CRM links, fiscal settings, personal-spending separation and the minimum Livro-Caixa page/export](../adr/0035-finance-core.md); [accounts payable and receivable titles, installments, settlement ledger entries, reversals, and CSV export](../adr/0037-finance-payables-receivables.md); [OFX/CSV statement import, encrypted bank memos, one-to-one ledger matching, unmatch history and cutoff-date summaries](../adr/0038-bank-reconciliation.md); [consolidated invoices](../adr/0039-consolidated-invoicing.md); [cash-flow forecasting, receivable aging, stored economic indices, deterministic late charges, and generic reminder outbox](../adr/0040-finance-cash-flow-and-collection.md); [case expenses and reimbursements](../adr/0041-case-expenses-and-reimbursements.md); [Asaas boleto/Pix charges, encrypted firm credentials and callback inbox, idempotent write-off, title cancellation, CRM erasure/merge handling, and four-attestation production-boleto gate](../adr/0042-boleto-pix-charges.md); [client-fund receipts, per-client liability subledger, pass-on deadlines, fee authorization and immutable accounting statements](../adr/0043-client-funds-and-accounting-statements.md); [annual budgets, recognition-basis books, accountant CSVs (including the separate current client-funds liability), and financial-document retention](../adr/0044-finance-budgets-books-and-retention.md); [case-linked fees, title-level sucumbência recognition and splits](../adr/0045-case-linked-fees-and-sucumbencia.md). Charges snapshot #48 multa and contractual monthly interest; legal IPCA plus legal-rate charges remain computed in ActaZ.
- **Roles & Permissions**: two-tier RBAC (Profiles + Permissions), scoping by practice area/client/case value/module, LGPD/EOAB confidentiality controls, user lifecycle & instant revocation, segregation of duties, audit log
- **Reports**: conversion, losses, KPIs, finances, win-rate, tasks
