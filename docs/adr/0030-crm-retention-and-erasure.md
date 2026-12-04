# 0030. CRM retention and erasure

**Status:** Accepted

**Issue:** #113

## Context

CRM rules 4, 5 and 15 set separate retention periods for lost leads, unanswered intake and closed client engagements. Firm staff need a scoped erasure request and ethical conflict screening after eligible leads and clients are erased.

## Decision

Use the [retention schedule](../domain/retention.md#crm-contacts-and-conflict-records) and shared Civil Code art. 132 §3º calculation. The sweep uses a PostgreSQL advisory lock and walks contacts in firm-scoped batches. Each transition rechecks the due date under lock and commits separately. A case edit holding a row lock defers processing until the next sweep. Writers acquire the firm lock before contact, membership, opportunity and follow-up locks.

Erasure, audit, conflict retention and aggregate upserts share one transaction. A transaction-local `actaz.crm_erasure` setting admits deletes on protected CRM tables. Conflict records are append-only with scoped purge and encrypted-column key rotation. Only administrators can view decrypted retained names. CRM screening reuses the conflict matching rules with a distinct source.

Retained opposing parties keep a plaintext normalized `name_key` in the JSON so trigram fuzzy screening can compare names, as it does in `opportunity_opposing_parties`. Display names and document numbers are encrypted. Document comparisons use firm-scoped blind indexes, which key rotation recomputes from the retained ciphertext. The record keeps the minimum evidence for conflict screening under LGPD art. 16 I and CED arts. 19–21. Rotation cannot rebuild indexes for earlier records that contain only a document index.

When a former client is anonymized, keep one `ex_cliente` record if an opportunity has an opposing party or the client has a linked legal case. It contains the encrypted client identity, encrypted opposing-party names and documents with screening indexes, dates, and engagement start/end years. It has no purge date and exists only for conflict screening while the firm exists. This implements the #81 M3 round Q24 decision under CED arts. 19–21 and 35–36 and LGPD arts. 7º II and 16 I. Ex-lead records remain `ex_lead` and purge after five years.

Sealed legal cases qualify a former client for a registry row, but none of their counterparties are copied. Their existing case-screening path retains sealed-case visibility checks, redaction and disclosure logging. Engagement start year is the earliest available case opening, case creation, opportunity win, opportunity creation or contact creation year, capped at the latest case-closure year so inconsistent historical dates cannot block anonymization.

Closed client contacts are anonymized in place. Law and Domicílio links protect a contact against hard deletion because removing those links or cascading into M1 would affect a separate retention scope. A lead erased by request can have open opportunities. They roll up under the structured loss reason `outro`. The aggregate schema uses unique dimensions with nulls treated as equal to combine repeated processing across different contacts.

## Follow-ups

- #38 will combine live opportunities with historical aggregates.
- #59 will connect Vault attachment erasure.
