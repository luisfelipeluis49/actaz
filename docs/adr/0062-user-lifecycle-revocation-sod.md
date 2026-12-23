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
3. Cancels in-flight user-started background work (`agent_runs` in `queued`, `running`, or `aguardando_aprovacao` -> `cancelled` with `error_code = 'member_revoked'`). Firm-owned jobs (`ApplyRetention`, publication/Domicílio syncs, collection sweeps) keep running. `RunAgentSession` also re-checks `FirmUser::active_in_firm` before running.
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

## Amendment (2026-12-23, #472): sessions live on the server

**What was wrong.** ActaZ set no session driver, so laravel-rust 0.3.0 kept the whole session in the encrypted browser cookie. The
server had nothing to delete: section 2 above removed rows that nobody wrote, and a normal logout ended nothing. The per-request
check protected removed and suspended members only.

**Measured** on a local copy with demo data. Each round signs in, starts 12 page requests, logs out while they run, then asks with
the old cookie and with the cookies the browser has at the end. "Remember me" rounds send the pages with only the remember cookie.

| Setup | Logouts | Old cookie still works | Browser still signed in |
| --- | --- | --- | --- |
| before, `cookie` | 53 | 53 | 28 |
| before, `cookie`, "remember me" | 43 | 0 | 18 |
| only the driver changed to `database` | 26 | 0 | 0 |
| only the driver changed to `database`, "remember me" | 47 | 0 | 14 |
| this amendment | 112 | 0 | 0 |
| this amendment, "remember me" | 120 | 0 | 0 |

An earlier run counted 4 of 47 for `file`: it checks that the file exists and then renames a new one over it.

**Decision.**

1. `src/config/session.rs` makes `database` the driver and turns the payload encryption on when `SESSION_DRIVER` and
   `SESSION_ENCRYPT` are not set. The automated tests stay on `memory`, except `tests/session_ending/`.
2. In production the web server refuses to start with `cookie`, `file` or `memory` (`services::session_driver_check`).
3. **"Remember me".** A request with only the remember cookie opens a new session, so the driver alone does not help against a page that
   answers after the logout. Such a session now stores a SHA-256 of its remember token and ends when the user's token is replaced
   (`security_hardening::{note_remember_token, outlived_its_remember_token}`, the check runs in `ensure_active_membership`). A logout replaces the token for all devices,
   so it also ends the sessions that a remember cookie opened on other devices. Sessions opened there with the password stay.
   The note is made where a request first loads its user (`HandleInertiaRequests`), before anything can answer. An answer that left before
   the note (409 for an old page version, 403 for an API token) stored a session that a later logout did not end.
4. Turning 2FA on or off also removes the remember token. Before, another device came back in with its remember cookie and
   without the second factor. "Remember me" must be ticked again afterwards.
5. A password change uses `Auth::update_password`. Before, it also signed out the device that made the change.
6. The daily `retention.apply` job deletes expired rows. laravel-rust does so only on 2 of 100 requests.

**Consequences.**

- One read and one write of `sessions` per request of the `web` group: the median of `/erp/juridico/prazos` went from 11.2–13.3 ms to 15.6–16.8 ms (three runs each, 300 requests one after
  the other, development build, local PostgreSQL).
- The table holds IP address and browser name in plain text, also of visitors of the public website and of the client portal, for as long as
  the row lives ([retention.md](../domain/retention.md), [ropa.md](../domain/ropa.md)).
- `sessions.payload` is not part of `sealed:rotate-keys`: it is written again on each request, dies after `SESSION_LIFETIME`, and stays
  readable through `APP_PREVIOUS_KEYS` until then.
- With `redis`, the `DELETE FROM sessions` statements of this ADR and of the 2FA change reach nothing. Removed members are still stopped by the per-request
  check and other devices by a new password, but a 2FA change does not end their open sessions. Use `database`.
- **Not changed:** "remember me" goes around the idle limit of a firm (`/adm/seguranca`), and by the same code the maximum session age. The session
  ends, and the next request signs in again with the remember cookie. It was so before; whether these limits should also end
  "remember me" is a decision for the owner.
