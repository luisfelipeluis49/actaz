# ActaZ review guide

For fresh reviewer agents (and humans). Read `AGENTS.md` §10 first. Review the diff, not the whole repo.

## What failure means here

ActaZ is a multi-tenant legal ERP. Report anything that can cause:

1. **Cross-tenant data leak**: a query, cache key, job or export that is not scoped by `firm_id`.
2. **Sealed-case exposure** (*segredo de justiça*, Art. 189 CPC): sealed data or court credentials unencrypted, logged, sent to an LLM, or shown in an error.
3. **Wrong deadline math**: any change to `src/support/deadlines/` without a hand-checked date test and a `rule_version` bump.
4. **LGPD / PII leak**: personal data in logs, telemetry, URLs, exports or error messages; missing consent or minimization.
5. **Unauthenticated or unauthorized mutation**: a write route without auth, firm membership, role checks or CSRF.

Everything else is secondary. A style nit never outranks one of these.

## Rules of evidence

- Every claim about behavior needs `file:line` evidence from the code you read. No evidence, no finding.
- Do not guess what a function does from its name. Open it.
- If you find a bug pattern, grep for **all** occurrences and list each one. Don't stop at the first.
- Say what input or state triggers the bug and what the wrong result is.

## §10 checks (always apply)

- New queries and handlers scope by `firm_id`. Cross-tenant or forbidden resources return a uniform 404, not 403.
- New encrypted column: covered by `sealed:rotate-keys`.
- New personal-data table: covered by erasure, contact merge, LGPD export, member removal, and the drop list in `tests/contact_consent_migration.rs`.
- Every export goes through `export_guard` with CSV formula neutralisation.
- `tests/sealed_cases.rs` is never edited. `llm_path_guard` changes are additive only. `src/services/agents/` stays at exactly 2 files.
- Concurrency: `set_config` only inside a transaction, `FOR UPDATE` plus revision checks, terminal-state replays rejected, no double `AT TIME ZONE`, unique migration timestamps.
- `package-lock.json` `name` field unchanged.

## Skip

- Lockfiles and generated code (except the `name` rule above).
- Style that CI already checks (`cargo fmt`, clippy, `vp check`, `scripts/stylus-guard.py`).
- Pre-existing issues the diff doesn't touch, unless they make the change unsafe.

## Output

- Group by severity: **Blocker**, **Should fix**, **Nits**.
- Cap **Nits at 5**. Drop the rest.
- Each finding: `file:line`, what is wrong, trigger, suggested fix.
- If nothing is wrong, say so. Don't invent findings.
