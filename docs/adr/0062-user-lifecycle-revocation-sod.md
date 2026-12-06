# ADR 0062: User Lifecycle, Instant Revocation, Segregation of Duties, and Access Review

- **Status:** Accepted
- **Date:** 2026-12-06
- **Issue:** [#75](https://github.com/luisfelipeluis49/actaz/issues/75)
- **Related:** [ADR 0019](0019-retention-and-erasure.md) (Retention & member removal), [ADR 0048](0048-agent-runtime.md) (ERP Agent Runtime), [ADR 0058](0058-client-portal.md) (Client Portal — separate auth realm, out of scope)

## Context

ActaZ already has two-tier RBAC (`profiles`, `permissions`, `profile_permission`, `firm_user`) and member removal with pseudonymization (ADR 0019, `services::member_removal`). Missing were: a visible membership lifecycle (`convidado`, `ativo`, `suspenso`, `removido`), instant revocation across sessions/tokens/background work, server-side segregation of duties (SoD) with firm-level admin relaxation for solo/small firms, and periodic access reviews.

## Decision

### 1. Firm Membership Lifecycle (`firm_user`)

- **States:** `convidado` (invited, `active = false`), `ativo` (`active = true`), `suspenso` (`active = false`, `suspended_at` set), and `removido` (`active = false`, `removed_at` set, never reactivated).
- **Invites:** `invite_token_hash` stores only the SHA-256 hex digest of a 48-char CSPRNG token (`invite_expires_at = invited_at + 7 days`). `GET` and `POST /convites/{token}` are rate-limited (`Throttle::per_minute(10)`). For brand-new users, acceptance atomically claims the `convidado` row and sets their name, password, and `email_verified_at`. For existing accounts (`email_verified_at IS NOT NULL` or prior non-invited membership), `GET /convites/{token}` reveals only the firm name and a masked e-mail, and acceptance requires either an active session as that user or their `current_password` without ever modifying `users.password` or `users.name`. Pending invites can be resent or cancelled by an admin.
- **Protections:** A member cannot suspend or remove themselves, nor suspend, remove, or demote (removing `adm.users.manage` and `equipe.gerir`) the last active admin of the firm; `ensure_not_last_active_admin` and the mutation run inside a single `db::transaction` holding `SELECT id FROM firms WHERE id = $1 FOR UPDATE`. Profile and lifecycle mutations require an optimistic `revision` column (stale-tab guard).
- **Permission:** Added `equipe.gerir` seeded to `Administrator`; `FirmUserPolicy::manage` accepts either `adm.users.manage` or `equipe.gerir`.

### 2. Instant Revocation (Defence in Depth)

Suspending (`POST /adm/users/{member_id}/suspender`) or removing (`DELETE /adm/users/{member_id}`) a member immediately executes `services::user_lifecycle::revoke_member_access`:

1. Deletes all rows in `sessions` for `user_id` and clears `users.remember_token` **only when the user has no remaining active membership in another firm**; otherwise revokes only the suspended/removed firm's delegated OAuth tokens and in-flight user-started background work.
2. Deletes delegated OAuth tokens (`connector_connections`, `connector_oauth_states`) for `(firm_id, user_id)`.
3. Cancels in-flight user-started background work (`agent_runs` in `queued`, `running`, or `awaiting_plan_approval` -> `cancelled` with `error_code = 'member_revoked'`). Firm-owned jobs (`ApplyRetention`, publication/Domicílio syncs, collection sweeps) keep running. `RunAgentSession` also re-checks `FirmUser::active_in_firm` before running.
4. **Per-request check (`ensure_active_membership` middleware + `auth::login` + `HandleInertiaRequests`):** Every `/erp*` and `/adm*` route runs `ensure_active_membership` against the session's `current_firm_id` (or falls back to an active membership when unset), rejecting suspended, removed, or invited-only memberships for that firm with `403` and invalidating the session even if a session row or in-memory/cookie session survives. `auth::login` validates active membership and sets `current_firm_id`.
5. **Channels:** `src/routes/channels.rs` currently contains only the framework placeholder; any future private or presence channel must authorize via `FirmUser::active_in_firm`.
6. **Reactivation:** Transitions `suspenso` -> `ativo` and restores login access, never restoring old sessions or tokens.

### 3. Segregation of Duties (SoD)

A fixed, documented rule table in `src/services/sod.rs` (`SodRule`) enforces conflicting duties server-side:

| Rule key | Conflicting duties | Static profile permission pair |
| --- | --- | --- |
| `finance_title_settle` | Register finance title/expense vs settle/pay it | `expense.log` + `finance.manage` |
| `bank_reconciliation_match` | Register ledger entry vs reconcile bank statement | `finance.manage` + `adm.finances.manage` |
| `timesheet_approve` | Log time entry vs approve time entry | `timesheet.log` + `timesheet.approve` |
| `proposal_approve` | Author fee proposal vs approve/accept proposal | `crm.funnel.manage` + `law.billing.manage` |
| `client_funds_release` | Request/authorize client-fund retention vs release statement | `finance.manage` + `law.billing.manage` |
| `secrecy_lift_decide` | Record secrecy lifting vs release sealed case to firm | `law.cases.sealed.manage` + `law.cases.all.view` |
| `erasure_request_decide` | Draft LGPD erasure request vs decide it | `law.erasure_requests.manage` + `law.cases.manage` |
| `deadline_double_check` | Upload filing proof vs double-check/approve deadline | `law.cases.manage` + `law.deadlines.double_check` |

- **Override policy:** An admin may relax any rule per firm (`sod_overrides`) with a mandatory justification (minimum 10 characters), logged as `sod.rule_relaxed` (and `sod.rule_restored` when revoked). Every use of a relaxed rule logs `sod.override_used` to `activity_log`; every refusal logs `sod.refused`.
- **Static profile check:** `adm::users::index` and `adm::users::update` check each profile's permissions against the pairs above and surface pt-BR warnings when a profile holds both sides.

### 4. Access Review ("Revisão de acessos")

- `GET /adm/users/revisao-acessos` lists every firm membership with profile, permissions, `last_accessed_at` (throttled update every 15 minutes in `ensure_active_membership`), dormant flag (`>= 90` days without access), and over-privileged / SoD conflict highlights.
- `POST /adm/users/revisao-acessos` inserts an immutable row into `access_reviews` (protected by a `BEFORE UPDATE OR DELETE OR TRUNCATE` trigger) and logs `access_review.confirmed`.
- `GET /adm/users/revisao-acessos.csv` exports the report with `Cache-Control: private, no-store` and formula-injection escaping.

## Consequences

- Revoked or suspended members cannot complete a single subsequent request, even under cookie/memory session drivers or with a surviving session row.
- Solo practitioners can relax SoD rules with documented justification while preserving a full audit trail.
- All ADM team and access-review pages render with `.without_ssr()`, `encrypt_history(true)`, and `Cache-Control: private, no-store`.
