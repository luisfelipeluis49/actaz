# ADR 0003: Single-Database Multi-Tenancy Scoped by `firm_id`

- **Status:** Accepted
- **Date:** 2026-12-02

## Context

ActaZ is a multi-tenant SaaS for Brazilian law firms. Each firm (`Firm`) owns its contacts, cases, deadlines, tasks, documents, financial entries, and audit logs. Cross-tenant data leakage is unacceptable under LGPD and EOAB confidentiality rules.

## Decision

We use a **single PostgreSQL database with `firm_id` on every tenant-owned table**, enforced at the application layer:
- Every tenant-owned table includes `firm_id BIGINT NOT NULL REFERENCES firms(id)`.
- Authenticated ERP requests resolve the active `Firm` via middleware/extractor (`CurrentFirm`) from the user's `firm_user` membership (or session active firm), rejecting unassociated users.
- Public website routes resolve `Firm` by request `Host` header (`firms.domain`), falling back to `ACTAZ_DEFAULT_FIRM_SLUG` in local development.
- Every query on a tenant-owned model MUST scope by `firm_id`, and policies verify `record.firm_id == current_firm.id` (returning `404` when cross-tenant isolation should not reveal existence).
- Cross-tenant isolation is verified by automated feature tests in `tests/`.

## Consequences

- Simple migrations, backups, and connection pooling on Serverless Postgres.
- Requires discipline: every new tenant-owned model and handler must have a policy and cross-tenant isolation test.
- Future option: PostgreSQL Row-Level Security (RLS) can be layered on without schema redesign because `firm_id` is already ubiquitous.
