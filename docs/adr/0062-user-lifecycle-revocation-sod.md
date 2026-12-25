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
- **Said before the form (#519):** the page of titles knows which titles the person may not settle or cancel (`own_titles`). In the place of the form it says why, whether anybody else in the firm could do it, and where an administrator relaxes the rule. The server's check stays the one that decides, and looking at the page is not logged.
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
- "Remember me" went around the idle limit and the maximum session age of a firm. Changed on 2026-12-24, see the next amendment.

## Amendment (2026-12-24, #476): limits end "remember me", waiting logins, files without a session

**1. The limits of a firm also end "remember me"** (owner decision). Before, the session ended and the next page signed in again with the
remember cookie.

- The middleware `refuse_remember_me_under_limits` runs before the first load of the user. When a request has a remember cookie and no
  signed-in session, and **any** active firm of the person has an idle limit or a maximum session age, the request goes on as a guest and the
  browser loses the cookie. The person types the password, and the second factor if it is on.
- Why any limit, and not "longer than the limit": the cookie does not say how long the person was away, and the session row that knew it
  is deleted after `SESSION_LIFETIME`. Why any firm: the cookie does not say which firm the person worked in.
- **What people notice:** in a firm with a limit, "Manter conectado" has no effect. After 120 minutes without a request (`SESSION_LIFETIME`) the
  password is asked, also when the limit is 24 hours or 30 days. `/adm/seguranca` and the login page say so.
- An open session follows the limits of its current firm, as before. A new or changed limit counts from the times that the session has: its
  last request, and its start. For a session that a remember cookie opened before there was a limit, the start is that moment and not the last
  password.
- The user's remember token is not replaced, because it belongs to all devices. So the refusal does not sign out other devices. Each of them follows
  the same rule: it stays signed in until it reaches the limit, or until `SESSION_LIFETIME` passes without a request. A copy of the refused cookie is refused as well, for as long as a firm of the person has a limit. When the last limit is
  removed, a copy that is still in a browser works again.
- The client portal and the public website go on as for a visitor. The portal has its own session cookie, which this does not touch.
- An expired session now answers a JSON request with 401; before, it redirected to the login page.

*Not chosen:* a second encrypted cookie, or a table of devices, with the time of the last request. Either would let "remember me" work until the limit
is really reached, at the price of one more write per request or one more table with personal data. It can be added later without
changing the rule above for a browser that has no such note.

**2. A login that waits for the 2FA code ends with a password change.** The password step gives the session a new id and stores a SHA-256 of the
password hash in it. The code step compares it before it checks the code, so a refused login uses up neither a code nor a recovery code. A
login that was waiting during the deploy has no note and starts again.

**3. `robots.txt`, `sitemap.xml`, `/site-assets/logo` and `/site-assets/favicon`** are outside the `web` group (`routes::site_files`): no session row and
no cookie. They find the firm by the host, as before. Their 404 is now the plain page of the framework instead of the Inertia error page.

## Amendment (2026-12-25, #519): a forgotten password, signing out everywhere, the page of a suspended person

**1. "Esqueci minha senha".** Before, nobody could recover a password, and a firm with one administrator was locked out.

- **The token** comes from the password broker of laravel-rust 0.5 (`Passwords`): 32 random bytes, kept in the cache only as an HMAC, good
  for one use and 60 minutes, one per person. Of two requests with one link, one wins. `services::password_recovery` adds the rest.
- **The answer** is the same for every address. The search for an account runs in the background after the answer, so the time does not tell
  either. A refused link takes at least 250 ms, with or without an account. The rules of the firm are checked only after the token.
- **Limits.** Per typed address one link in 90 seconds and five in an hour; over the limit the page says the same and sends nothing. Per client
  five requests a minute, then 429. The broker itself keeps an older link for 60 seconds; because our pause is longer, each request that is
  accepted ends the older link.
- **The link** leads to the domain of the firm (`firm_origin`, as invitations do), never to the host of the request. It is the firm of the open
  page if the person is active there, else their first active firm. Token and address stand behind the `#`: a browser does not send that part, so
  it is not in the log of the server or of a proxy, nor in a `Referer`. The page takes it out of the address bar at once and sends it in the form.
  Opening the link, as mail scanners do, uses nothing up.
- **Who gets a link:** a person with at least one active membership.

  | Membership | Link | Why |
  | --- | --- | --- |
  | active in any firm | yes | also with an open invitation, or a suspension, in another firm |
  | only suspended | no | a suspension ends the access at once; a new password would open nothing |
  | only invited | no | the invitation is the way in; an administrator can send it again |
  | removed | no | the account no longer has the e-mail |

  The membership is asked again when the link is used, so a suspension in between makes the link worthless.
- **A reset ends** every session, remember cookie and login that waits for its code, and clears the failed-login counters of the account from every
  IP address (`login_attempts.account_hash`). It does **not** turn the second factor off, and it does not clear the counter of wrong codes. Nobody is signed in by
  a reset. The person gets the notice "Sua senha foi alterada", without a link. The activity log gets `auth.password_reset`.
- **An open link ends** with a change of the password, with "Sair de todos os dispositivos", and with everything else that ends all sessions
  of a person: the suspension or removal from their last firm and a reset. The broker has no call for this, so `end_reset_link` deletes its cache
  entry `password_reset:web:{user id}`; a test pins that name, because laravel-rust does not promise it. ActaZ has no change of e-mail; the broker
  binds a token to the address, so that would end a link too.

  *Why not bind the link to a digest of the password hash and the e-mail:* "Sair de todos os dispositivos" changes neither, so the link would
  live on. And deleting the entry also stops a reset that has already checked its link: the broker lets only the request go on that deletes it.
- **The page of the link needs no session.** `/redefinir-senha` opens and accepts the form when the session of the browser has expired, or when an
  administrator must still set up the second factor. An expired session does end there. After a reset, this browser forgets whoever was signed
  in, with their remember cookie; their other devices stay signed in.

*Not chosen:* a table of our own for the tokens. It would let the password and the token change in one transaction, at the price of our own code for the most
sensitive part. With the broker, a failure between the two leaves the old password in place and the person asks for a new link.

**2. "Sair de todos os dispositivos"** on the security page ends every session and remember cookie, this device included, like the button of the
client portal. API tokens are not sessions and stay.

**3. A person without access reads why.** It depends on whether a session is left.

- **Their only firm suspends them:** all sessions end at once, as before, so the next click leads to `/login`. That page cannot say more, because
  the server no longer knows who asks. After the right password, and the second factor if it is on, the login says that the access is suspended
  or ended, or that the invitation is still open, and to ask an administrator. With a wrong password the answer is the one for every address.
- **They have a second active firm:** their sessions stay. A session that works in the firm that ended the access gets a page, with status 403,
  that says "Acesso suspenso" or "Acesso encerrado" in place of the bare "403 Forbidden". JSON requests still get a plain 403.
- **Their only firm removes them:** the account loses its name and e-mail at once, so their login gets the answer of an unknown address. To
  tell them more, ActaZ would have to keep the address of a person whose data it has just erased. The firm tells them.

No message names the firm, the person or the reason. The membership is asked again after the code of the second factor, so an access that ends
while a login waits is not opened.

## Amendment (2026-12-25, #519): a lost second factor

Before, a member who lost the phone and the recovery codes could not get in again without somebody editing the database.

**1. An administrator resets it** (`POST /adm/users/{member_id}/verificacao`, `adm.users.manage`; `services::two_factor_reset`).

- They give a reason, their own password, and their own code if they use one. Wrong passwords count for the login lockout, wrong codes for the
  2FA lockout. The target is checked first, so a refused request uses up no attempt.
- The key and the recovery codes of the member are deleted, all their sessions and remember cookies end, `auth.2fa_reset` goes to the activity log
  with the reason, and the member gets an e-mail that says who did it. The password stays as it is.
- Every firm in which the member is active gets its own entry in the activity log, because the change touches the login to all of them. This matters
  for the server command below; an administrator can only reset somebody of one firm.
- Nobody resets their own second factor here. Only an active member can be a target.
- **A person who also belongs to another firm is refused.** The second factor belongs to the person, not to a membership, so one firm would
  weaken the login of the other one. A suspended membership there counts too, because it can be lifted; an open invitation does not count. The message
  does not say that there is another firm. *Not chosen:* asking the other firm to agree (it would tell each firm about the other), and a second factor
  per firm (the login happens before a firm is chosen).

**2. Whoever runs the server resets it** with `app user:reset-2fa --email … --reason …`, for a firm whose only administrator is locked out and for the people
that a firm may not reset. It is a command and not a page: the right to run it is the access to the server. [deploy.md](../deploy.md#a-locked-out-administrator-519)
says how to check who is asking.

**3. The QR code** for the authenticator app is drawn in the page as an SVG by `uqr` (MIT, no dependencies of its own). The key goes to no other service.
