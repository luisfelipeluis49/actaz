# Go security checklist

Kisso and Vetto apply this list to every Go PR of the migration (issue #258).
Each line says how to check it in review.

- `auth.Authorize` runs after route binding and before any data access. Check the handler: no query or model load comes before the ability check.
- No mass assignment. Request structs list exact fields and `Rules()` validates every input. Check that no handler binds a request straight into a model.
- Secrets and sensitive fields carry `json:"-"` and never appear in Inertia props, logs or errors (`models.User` password and remember token are the pattern).
- Collections serialize as `[]T{}`, never `null`.
- Every tenant query is scoped by `firm_id` (`tenancy.InFirm`, `tenancy.InCurrentFirm`), and cross-tenant access returns a uniform 404 (AGENTS.md section 10). No firm in context matches nothing.
- Concurrent edits of one row or one invariant take `SELECT ... FOR UPDATE` in a transaction and re-check the guard on the locked row (see `support/team`).
- Sealed-case encryption and key rotation behave exactly as in Rust.
- Money stays in integer cents. Deadline logic is a pure move with no `rule_version` change.

Related: [ADR 0077](../adr/0077-laravel-go-toolchain.md), [go-dev.md](go-dev.md).
