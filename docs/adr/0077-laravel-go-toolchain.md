# ADR 0077: Laravel for Go toolchain and repository layout

- **Status:** Accepted
- **Date:** 2026-12-11
- **Issue:** [#258](https://github.com/luisfelipeluis49/actaz/issues/258) (Go migration, wave 0, task F1)
- **Related:** [ADR 0002](0002-stack-and-pinned-laravel-rust.md) (Rust pin, superseded at CUTOVER), [ADR 0074](0074-laravel-rust-0-3-0-upgrade.md), [F0 contract](../migration/contract/README.md)

## Context

The owner decided to port ActaZ to Laravel for Go in phased waves (`docs/owner-decisions.md`, 2026-12-11). F1 adds the Go toolchain beside the Rust tree, which stays untouched as the read-only oracle (tag `rust-final`, commit `857837d`) until CUTOVER.

## Decision

### Versions and pinning

| Component | Version |
| --- | --- |
| Go | `1.27.5` (laravel-go needs `go 1.27`) |
| `go.laravel.com` | `v0.3.0` (module path is `go.laravel.com`, not `go.laravel.com/laravel`) |
| golangci-lint / govulncheck | `v2.16.0` / `v1.11.0`, pinned once in the `Makefile` |
| Node, PostgreSQL | unchanged (`24.15.0`; same pgvector image as the Rust job) |

- `go.mod` has `go 1.27` and `toolchain go1.27.5`; `actions/setup-go` reads the toolchain through `go-version-file`. `ignore ./node_modules` and `ignore ./target` keep `./...` out of the npm and Cargo trees.
- `go.mod` and `go.sum` are committed; CI never runs `go mod tidy`.
- `go.laravel.com` is upgraded only in a dedicated PR that reads the module's `docs/upgrade.md`, runs the `upgrading-laravel-go` skill and records breaking changes in an ADR. Dependabot's gomod ecosystem ignores it.
- A transitive dependency may be raised above the framework's minimum when `govulncheck` reports a reachable vulnerability. F1 raised `golang.org/x/net` to `v0.64.0` (GO-2026-7051), which moved `golang.org/x/crypto` to `v0.60.0`.

### Module path

`github.com/luisfelipeluis49/actaz`. The framework docs name the module `app`, but nothing requires it (`make:job` reads `go.mod`). Read `app/...` imports in framework docs and skills as `github.com/luisfelipeluis49/actaz/...`.

### Layout

Go packages sit at the repository root as the framework's directory guide prescribes: `bootstrap/` (`Options()`), `routes/`, `models/`, `policies/`, `services/`, `database/{migrations,seeders}`, `resources/resources.go`, `tests/`. Handler packages (`handlers/<resource>/`) arrive with the first feature wave.

- `handlers/`, not `app/http`: the scaffold's `/app` binary name would otherwise make an `app/` directory easy to ignore by accident.
- Go and Rust files share `database/migrations`, `database/seeders` and `tests/`; Cargo compiles only `*.rs`. Go `migrations.All` and `seeders.All` start empty: the baseline wave ports `docs/migration/contract/schema.sql` as one squashed migration rather than replaying 103 Rust migrations.
- The Go root view is `resources/go-views/app.html`, because the Rust `resources/views/app.html` uses the Rust template syntax. CUTOVER moves it to `views/`.
- No `User` model, auth or Inertia middleware yet: they belong to the auth wave and need the real schema.
- `RefreshDatabase` needs a Postgres role that may create databases and never touches the database `DATABASE_URL` names.

### Rust oracle

`make check` and the `rust` job are unchanged until CUTOVER, when a tag-then-delete PR removes the Rust tree and `check-go` merges into `check`.

## Consequences

- Two stacks build in one repository until CUTOVER; `make check` and `make check-go` both stay green.
- The Go job does not build the frontend; the `frontend` job still does. Add npm steps to the Go job when a Go test needs `public/build`.
- Setup and day-to-day commands live in [go-dev.md](../migration/go-dev.md).
- The Go security checklist every Go PR is reviewed against lives in [go-security-checklist.md](../migration/go-security-checklist.md).
