# ADR 0083: Agent Panel API, Run Control, and Contact Context

- **Status:** Accepted
- **Date:** 2026-12-21
- **Issue:** #393
- **Related:** ADR 0014 (sealed cases), ADR 0019 (retention & erasure), ADR 0021 (CRM intake & consent), ADR 0048 (agent runtime), ADR 0050 (plan approval), ADR 0051 (agent audit), ADR 0052 (multimodal input)

## Context

The assistant lived on its own pages: every action redirected to the session page, so a panel in the ERP shell would have pulled the user off their screen. A step showed only `running`, a run in execution could not be stopped, and a run whose job died stayed `running` forever. Without a case, a conversation had no subject at all.

## Decision

### 1. One handler per action, two answers

The existing routes answer JSON when the request prefers `application/json` and is not an Inertia visit (`X-Inertia` header); everybody else gets the redirect of before. Authorization, validation, and creation paths are shared; only the answer differs (`Client` in `src/http/handlers/law/agents/client.rs`). Errors follow the framework: a JSON client gets 401, 403, 404, 409, and 422 as JSON bodies, never a redirect.

`GET …/agentes/painel` and `GET …/agentes/runs/{run}` are new and exist only for the panel; a page visit is sent to the matching page. This data is never put into shared Inertia props, because the history of other pages is not encrypted.

Every answer of these routes carries `Cache-Control: private, no-store`, refusals and redirects included. The framework sets no such header on an error, so one middleware does it for the whole group (`private_no_store`, `src/routes/web/law_agents.rs`), outside the login check. What is refused before a request reaches the group, such as an expired CSRF token, says nothing about the assistant and goes without it.

### 2. One view, one redaction rule

The panel, the single run, and the session page are built by the same functions (`run_view.rs`), so a sealed or unreachable case is redacted identically. A restricted run also shows no tool activity, no link to the created record, and **no contact**: the id alone could tell a colleague who a sealed case is about.

The panel is polled every two seconds, so `run_rows.rs` loads each table once for all listed runs, and `agent_run_access` applies the case rule in batches. A test pins that ten runs need as many queries as two; another compares the batched rule with `resolve_case`.

A run waits for the user when its plan needs approval or when it has ended with an undecided proposal. Unfinished runs are always listed, however many there are. Nothing ends the wait for a decision, so of the finished runs that wait only the newest twelve are listed; `counts.waiting` keeps the true number. The latest other finished runs fill the list up to twelve.

### 3. A closed run stays closed

- Stopping is an atomic update from `queued` or `running` to `cancelled`, which also closes the open subtasks and logs `agent_run.stopped` with ids only. It works with the AI turned off.
- The runner asks whether the run is still `running` before every model call, tool call, and stage. Storing the plan and creating the subtasks lock the run, and every final write is conditional on `running`. A late result is dropped.
- A proposal is recorded only on a run that is `running`, under the lock of the insert. Otherwise the tool call fails with 409, which ends the step.
- A model call already in flight is not aborted; its tokens are spent and its message is kept for the audit, except after an erasure (section 4).
- `agent_runtime.sweep_stalled` runs every minute and fails runs that were `running` for longer than the job may live (`RUN_JOB_LIFETIME`, two minutes, the timeout of the job itself) with the existing code `timeout`. The same rule sets `stalled` in the view.
- That time counts from `updated_at`, which the job sets when it takes the run. `started_at` keeps the first planning time and may be days old when a plan is approved late, so the view shows the later of `started_at` and the approval by a person.
- Proposals recorded before a stop can still be decided.

### 4. A contact as context

`contact_id` stands next to `legal_case_id` on `agent_sessions` and `agent_runs`, with a tenant-safe foreign key. It is checked with `ContactPolicy` on every request, follow-ups included; a contact that is missing, anonymized, of another firm, or not visible is a 404. The prompts receive only the id, as they do for the case.

The link makes these runs personal data of the contact:

- Both erasure paths (lead erasure and the partial anonymization of a client) scrub the runs, cancel unfinished ones, reject undecided proposals, and cut the link. Merging moves it to the kept contact.
- A model or tool call that was in flight during the erasure is still recorded, for its numbers, but without its content, like the earlier ones: the insert locks the run and finds that the link was cut since the call started (`agent_run_control::erased_placeholder`).
- The transaction that stores a conversation or a follow-up holds the contact before its first insert. An erasure or a merge then waits and finds the new rows, or it came first and the request gets a 422 on `contact_id`. The order of these locks is written down once, at `crm_retention::hold_contact`.
- Attachments of a run without a case are filed under the contact in the vault and follow the rules of the contact's other documents: erased with a lead, kept for a client whose records the firm must retain, moved by a merge, and listed without title or content in the LGPD export.
- Prompts and answers are not part of the LGPD export: they are internal work of the firm, as they already are for cases.

## Consequences

- The shell can follow, decide, and stop runs without leaving the current page, and the pages keep working as before.
- A test client that asks for JSON now gets JSON from these routes; tests of the redirect have to send `X-Inertia`.
- A run can no longer stay in execution for much longer than three minutes.
- A stopped run and a cancelled plan share the status `cancelled`; only the latter has a `cancelled` entry in its plan revisions.
