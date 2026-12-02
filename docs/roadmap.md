# ActaZ Roadmap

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
