# ADR 0076: Database role least privilege

- **Status:** Accepted
- **Date:** 2026-12-10
- **Issue:** [#223](https://github.com/luisfelipeluis49/actaz/issues/223)
- **Related:** [ADR 0003](0003-multi-tenancy.md) (tenant isolation), [ADR 0014](0014-sealed-cases-encryption-and-visibility.md), [ADR 0047](0047-vault.md)
- **Follow-up:** [#254](https://github.com/luisfelipeluis49/actaz/issues/254) (AAD-bound column encryption)

## Context

ADR 0003 isolates tenants by an application-level `firm_id` on every tenant table. **There is no Postgres row-level security**
(no `ENABLE ROW LEVEL SECURITY`, no `CREATE POLICY`). A role that "bypasses RLS" therefore does not break tenant isolation: the
real risk is an over-privileged runtime role.

The runtime role is also the migration role: `docs/deploy.md` runs `app migrate --force` with the same binary and `DATABASE_URL`.
On Laravel Cloud that role owns its tables. This is expected and stays allowed.

## Decision

In production, when the process serves HTTP, the app reads the attributes of `current_user` from `pg_roles` at boot
(`src/services/db_role_check.rs`):

| Role attributes | Result |
| --- | --- |
| `rolsuper` | Refuse to start |
| `rolbypassrls` or `rolcreaterole` (not superuser) | Start, `tracing::warn!` |
| anything else, including `rolcreatedb` alone | Start |

- Owning tables is never flagged.
- The check runs from the `booted` hook in `src/app.rs`. The framework boots before it picks a command, so the hook inspects the
  process arguments and skips `migrate`, `db:seed` and every other console command. It never runs in Local or Testing.
- **Changed on 2026-12-24 (#486, [ADR 0090](0090-first-production-start.md)):** when the query fails, the app asks again for
  up to 30 seconds and then refuses to start. Before, it logged a warning and kept booting, so a server that started
  before its database skipped the check. When `pg_roles` has no row for the role, it still logs a warning and keeps booting.
- **Also since then**, the check runs for every `APP_ENV` except `local`, `testing` and `staging`, so a misspelled
  `production` does not turn it off.

**Why a superuser is refused:** it bypasses every grant and can read files and run programs on the database host, so one SQL
injection or a leaked `DATABASE_URL` would expose all firms, sealed cases and the encrypted columns' ciphertext at once.
BYPASSRLS and CREATEROLE only warn: they are dangerous but have no effect on today's `firm_id` isolation, and managed hosts
sometimes grant them to the application role.

`APP_ENV` defaults to production (`src/config/site.rs`), so `.env.example` sets `APP_ENV=local`.

## Consequences

- Deployments must use a role without SUPERUSER (see `docs/deploy.md`).
- A separate, less privileged migration role (DDL only at deploy time, a role without DDL at runtime) is a possible future step.
  It is out of scope here.
- Column ciphertext is not bound to firm or column (framework AES-GCM with empty AAD); the Vault envelope is. Tracked in
  [#254](https://github.com/luisfelipeluis49/actaz/issues/254).
