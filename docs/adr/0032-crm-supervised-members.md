# ADR 0032: Supervised members and CRM opportunity assistants

- **Status:** Accepted
- **Issue:** #124
- **Legal basis:** [CRM legal rules](../domain/crm-legal-rules.md), rule 6 (EOAB art. 1º II, art. 3º §2º and art. 34 I)

SupervisedLawyer memberships require a supervision kind: `estagiario` or `advogado_supervisionado`. Both have the same rights in M2. Firms use the AutonomousLawyer profile for full-rights lawyers. The migration backfills existing supervised memberships as interns with no supervisor. Administrators can choose an active Administrator or AutonomousLawyer from the same firm as supervisor. Memberships cannot supervise themselves.

A supervised member keeps ordinary read access. They can read and edit encrypted contact triage fields, log interactions, complete or cancel follow-ups, and move between open stages, including lawyer-only open stages, only when assigned to assist the opportunity under its responsible lawyer. The CRM shows the named-supervisor notice. Responsible assignment, terminal moves, proposal management, conflict release, erasure, merging, settings and templates remain outside the assistant role.

Administrators and the responsible lawyer can set or clear the assistant with `PUT /erp/crm/oportunidades/{id}/assistente`. The assistant must be an active supervised member whose supervisor is the responsible lawyer. The write records `opportunity.assistant_set` with the opportunity ID and nullable assistant membership ID. The follow-up sweep includes both memberships in its reminder metadata. When the opportunity has no responsible lawyer, active Administrators receive the reminder. Lead distribution retains its lawyer-only candidate pool.

Composite foreign keys constrain both links to the firm. Database triggers reject ineligible assignments and remove stale links when a supervisor leaves, changes profile, or is deactivated, when a member loses or changes their supervisor, or when the responsible assignment changes. Application writes share-lock the candidate membership before locking the opportunity. Triage and interactions lock the contact before the opportunity, and follow-up actions lock the opportunity before the follow-up.

Trigger-driven clearing is silent. When a supervisor is deactivated, removed or changes profile, when a supervised member's supervisor changes, or when the responsible member changes, the database clears the stale supervisor or assistant without writing a separate activity entry. The reason is recoverable from the existing responsible and supervisor change entries, so the audit log does not need a second record for each cascade.
