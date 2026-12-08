# ADR 0017: Strict secrecy per sealed case and a sealed-case view log

- **Status:** Accepted; amended by ADR 0019 (retention and erasure of the view log, #105)
- **Date:** 2026-12-03
- **Issue:** #99 (follow-up of the #81 legal review, item D1)
- **Amends:** ADR 0014, decision 1 (the partner exception)

## Context

ADR 0014 lets the firm's partners (active holders of `law.cases.sealed.manage`) see every sealed case without being
on its allow-list. The legal review of #81 (D1) noted:

- Lei 8.906/1994 (EOAB), Art. 15 § 3º (planalto.gov.br, checked 2026-12-03): "As procurações devem ser outorgadas
  individualmente aos advogados e indicar a sociedade de que façam parte." The procuração goes to each lawyer, not to
  the firm.
- So a partner not named in the procuração is not that case's "advogado constituído": CPC Art. 107, I ("salvo na
  hipótese de segredo de justiça, nas quais apenas o advogado constituído terá acesso aos autos") and Art. 189 § 1º
  ("restrito às partes e aos seus procuradores").
- A client may ask for an ethical wall even from other partners.

Owner decision (#81): partners keep seeing every sealed case **by default**; visibility is **not** extended to
everyone with `law.cases.view`; a case can be set to **strict secrecy**, which removes the partner exception for that
case; and every view of a sealed case is logged. Behaviour: `docs/domain/sealed-cases.md`.

## Decision

1. **A per-case flag inside the one visibility helper.** `legal_cases.strict_seal BOOLEAN NOT NULL DEFAULT false`,
   with `CHECK (NOT strict_seal OR is_sealed)`. `LegalCase::visible_to` becomes
   `firm AND (NOT sealed OR on the allow-list OR (NOT strict AND partner))`. `visible_ids`, `find_visible`,
   `can_view_id` and `find_visible_by_cnj` build on it, and `can_view` (the in-memory check used by policies) now
   asks the database through `can_view_id`, so there is one rule. Every surface that already went through the helper
   (lists, search, dossier, deadlines and proofs, agenda, tasks, appointments, hearings, publications and reviews,
   vault, stagnation alerts) follows strict secrecy without its own code.
   Alternative rejected: a separate "strict" check at each call site, since one missed site would leak.
2. **Who may set it.** Only a user **on the allow-list** who is a partner or the responsible lawyer
   (`LegalCasePolicy::manage_strict_seal`). Being on the list means nobody locks themselves out. It is a dedicated
   endpoint on the dossier panel (`PUT /erp/juridico/cases/{id}/sigilo-estrito`), not a case-form field, because the
   case form requires `law.cases.manage`. Turning it on or off logs `legal_case.strict_seal_enabled` / `_disabled`
   with `{}`.
3. **Unsealing turns it off** in `LegalCase::write_text` (every unsealing path goes through it), and the handler logs
   `legal_case.strict_seal_disabled`. Re-sealing starts non-strict.
4. **An append-only view log.** `sealed_case_views (firm_id, legal_case_id, user_id, surface, viewed_at)` holds ids
   and a surface name only, never case text. It is written by `SealedCaseView::record`: one insert per page view of a
   sealed case's own pages (dossier, edit form, deadline page, filing-proof download, publication, publication
   review, and authorized CRM conflict reports as described in [ADR 0025](0025-crm-conflict-check.md)), after the visibility and policy checks, and never for unsealed cases. The insert is in the handlers, not
   in `find_visible`, which also runs on POSTs and in loops. A trigger rejects `UPDATE` and `DELETE`, and the foreign
   keys have no `ON DELETE` action. The latest 50 views are shown on the dossier panel to whoever can see the case.

5. **Amendment (owner decisions, 2026-12-03, same PR):**
   - **Owners and administrators see every case.** A new permission `law.cases.all.view`, granted to the
     Administrator profile, makes every case of the firm visible, strict ones included. It is one more branch of
     `visible_to`: `... OR all-cases holder`. Their views of sealed pages are logged like anyone else's, and they may
     relax strict secrecy (`manage_strict_seal`), which also removes the lock-out gap below.
   - **Strict is the default.** `LegalCase::write_text` turns `strict_seal` on whenever a case goes from unsealed to
     sealed (creation, edit, re-sealing). A partner or the responsible lawyer on the list, or an administrator, may
     relax it to let the partners in. The column default stays `false`, so unsealed rows and existing factories are
     unchanged.

## Consequences

- A strict case disappears for partners not on its list exactly like any sealed case does for non-members: 404 and
  unlisted everywhere.
- Administrators (`law.cases.all.view`) can always reach a strict case, so no case is ever locked out of the product.
  Strict secrecy therefore walls a case off from partners who are not administrators, never from the firm's
  administrators; the view log is the control on their access.
- The view log grows with every sealed-page view and has no retention yet. TODO(legal): retention period (#81 B8/D5
  suggests 3–5 years); a purge will need a migration that relaxes the trigger.
- Because the view-log foreign keys block deletes, hard-deleting a firm, case or user with logged views fails.
  ActaZ has no hard delete of those today; LGPD erasure of a user (when built) must handle this log explicitly.
- List pages are not logged (cost and noise); only pages that open one sealed case are.

## Amendment (ADR 0019, #105, 2026-12-03)

- The view log's `legal_case_id` and `user_id` are plain ids, no longer foreign keys, so it never blocks deleting a
  user or a case. `user_id` is nullable, and `user_pseudonym` holds `usuario_removido_<uuid>` for a removed member.
- The trigger still refuses every ordinary `UPDATE` and `DELETE`. Inside a transaction that set `actaz.erasure`, it
  allows only the pseudonymization of a removed member and the deletion of an expired row.
- Retention (#81 F5): 5 years after the view or after the case's final archiving, whichever is later, applied by the
  daily retention job. The TODO(legal) above on retention is resolved.
