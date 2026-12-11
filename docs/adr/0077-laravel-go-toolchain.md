# ADR 0077: Laravel for Go toolchain and repository layout

- **Status:** Accepted
- **Date:** 2026-12-11
- **Issue:** [#258](https://github.com/luisfelipeluis49/actaz/issues/258) (Go migration, wave 0, task F1)
- **Related:** [ADR 0002](0002-stack-and-pinned-laravel-rust.md) (Rust pin this ADR will supersede at CUTOVER), [ADR 0074](0074-laravel-rust-0-3-0-upgrade.md), [F0 contract](../migration/contract/README.md), [capabilities](../migration/contract/capabilities.md)

## Context

The owner decided to port ActaZ from Laravel for Rust to Laravel for Go in phased waves (`docs/owner-decisions.md`, 2026-12-11): latest stable Go, laravel-go 0.3.x, tag the Rust tree and delete it later. F0 extracted the contract. F1 adds the Go toolchain next to the Rust tree without touching it: the Rust code, `Cargo.*`, `rust-toolchain.toml` and the Rust CI job are the read-only oracle until CUTOVER.

## Decision

### Versions

| Component | Version | Why |
| --- | --- | --- |
| Go | `1.27.5` (latest stable on 2026-12-11) | laravel-go's own `go.mod` says `go 1.27` |
| `go.laravel.com` | `v0.3.0` (git tag on `github.com/laravel/go-framework`) | latest 0.3.x; the module path is `go.laravel.com`, not `go.laravel.com/laravel` |
| golangci-lint | `v2.16.0` (config `version: "2"`) | built with go1.27.5 |
| govulncheck | `v1.11.0` | DB `vuln.go.dev` |
| Node | `24.15.0` | unchanged (AGENTS.md section 9) |
| PostgreSQL in CI | `pgvector/pgvector:pg16` | Go job; the Rust job keeps pg18 until CUTOVER |

`go.mod` declares `go 1.27` (the minimum the framework needs) and `toolchain go1.27.5` (the exact compiler). `actions/setup-go` reads the `toolchain` line through `go-version-file: go.mod`, so CI and developers build with the same compiler, and a local Go older than 1.27 downloads it on demand (`GOTOOLCHAIN=auto`). `go.mod` also has `ignore ./node_modules` and `ignore ./target` so `./...` never walks the npm and Cargo trees.

### Module path

`github.com/luisfelipeluis49/actaz`. The laravel-go docs and scaffold name the module `app` and import `app/...`; nothing in the framework requires that (`make:job` reads the module path from `go.mod`). Every `app/...` import in framework examples and in the `.agents/skills/*-go-*` skills is read as `github.com/luisfelipeluis49/actaz/...`.

### Pinning policy

- `go.laravel.com` is pinned by `go.mod` and `go.sum`; both are committed. `go.sum` is the integrity pin and CI never runs `go mod tidy`.
- The framework is upgraded only in a dedicated PR: read the module's `docs/upgrade.md`, run the `upgrading-laravel-go` skill, run `make check-go`, record breaking changes in an ADR. Dependabot's gomod ecosystem ignores `go.laravel.com`.
- Transitive dependencies may be raised above what the framework asks for when `govulncheck` reports a reachable vulnerability. F1 raised `golang.org/x/net` to `v0.64.0` (GO-2026-7051, fixed in 0.64.0; framework asks for 0.62.0), which also moved `golang.org/x/crypto` to `v0.60.0`.
- Tool versions (golangci-lint, govulncheck) are pinned in CI by `go install ...@version` and listed in `docs/migration/go-dev.md`.

### Rust oracle

The Rust application at commit `857837d` is tagged `rust-final`. Rust stays in the tree and in CI (`make check` and the `rust` job unchanged) until CUTOVER, then a tag-then-delete PR removes it. Until then nothing under `src/`, `Cargo.*`, `build.rs` or the Rust migrations and seeders is edited by Go work.

### Layout

Go packages sit at the repository root, as the framework's directory-structure guide prescribes:

```text
main.go                       laravel.Run(bootstrap.Options())
bootstrap/app.go              Options(): routes, views, db driver, migrations, seeders, services
routes/{web,api}.go           route files (health: framework route /up, plus /api/health)
handlers/<resource>/          one package per resource (handlers/system today)
models/ policies/ services/   models, policies (one per model), shared dependencies
database/migrations/          migrations.go (Go, empty until the baseline wave) next to the Rust *.rs
database/seeders/             seeders.go (Go, empty) next to the Rust *.rs
resources/resources.go        //go:embed go-views -> resources.Views
resources/go-views/app.html   Go-template root view
tests/tests.go, tests/feature/ test harness (tests.New) and feature tests
```

Decisions behind the layout:

- **`handlers/`, not `app/http`**: the framework guide uses `handlers/<resource>`, and the `.gitignore` entry `/app` (the binary the scaffold names `app`) would also hide an `app/` directory.
- **Go and Rust files share `database/migrations`, `database/seeders` and `tests/`**. Cargo only compiles `*.rs` (and `tests/*.rs`, `tests/*/main.rs`), so `.go` files are inert for it. The Go `migrations.All` stays empty; the baseline wave ports `docs/migration/contract/schema.sql` as one squashed migration instead of replaying 103 Rust migrations.
- **`resources/go-views/`, not `resources/views/`**: the Rust `resources/views/app.html` uses the Rust template syntax (`{{ vite(...) }}`), which Go's template engine cannot parse. The Go root view lives beside it until CUTOVER, when it replaces `views/app.html` and `go:embed` points at `views`.
- `resources/js`, `resources/css`, `vite.config.ts`, `package.json` and `tsconfig.json` are untouched. No `models.User`, auth middleware or Inertia middleware yet: they belong to the auth wave and would need the real schema.
- **Tests**: `tests.New` mirrors the scaffold (`laraveltest.Env` overrides plus `RefreshDatabase`). `RefreshDatabase` needs a PostgreSQL user that may `CREATE DATABASE`; it never touches the database `DATABASE_URL` names, it creates `<name>_test_<n>` copies. Locally always pass an explicit `DATABASE_URL` (see `go-dev.md`), never the `actaz` database.

### Local toolchain setup (no sudo)

```sh
# Go 1.27.5 from the official tarball into a user directory
cd "$(mktemp -d)"
curl -sSLO https://go.dev/dl/go1.27.5.linux-amd64.tar.gz
# verify against the sha256 listed at https://go.dev/dl/ before extracting
mkdir -p ~/.local/go-1.27.5.tmp && tar -C ~/.local/go-1.27.5.tmp -xzf go1.27.5.linux-amd64.tar.gz
mv ~/.local/go-1.27.5.tmp/go ~/.local/go-1.27.5 && rmdir ~/.local/go-1.27.5.tmp
export GOROOT=$HOME/.local/go-1.27.5 PATH=$HOME/.local/go-1.27.5/bin:$HOME/go/bin:$PATH GOTOOLCHAIN=local

go install github.com/golangci/golangci-lint/v2/cmd/golangci-lint@v2.16.0
go install golang.org/x/vuln/cmd/govulncheck@v1.11.0
```

Linux with the Homebrew Go (1.25.x) also works without these exports: `go.mod`'s `toolchain` line makes it fetch go1.27.5. The Laravel CLI (`laravel`, `~/.laravel/bin`) is optional; `laravel new app --go` produced the reference scaffold F1 was modelled on.

### CI

A separate `go` job in `.github/workflows/ci.yml`, alongside `rust`, `stylus` and `frontend`: Go from `go.mod`, Node `24.15.0`, `pgvector/pgvector:pg16`, Go module/build cache (`setup-go`) and npm cache (`setup-node`), the same steps as `make check-go`. The release `go build` runs only on `main`.

### Stylus guard

`scripts/stylus-guard.py` also measures every `*.go` file (500 lines, 20-line functions) with Go-aware masking of comments, strings, raw strings and runes; Go code starts with an empty baseline, so no cap is raised or grandfathered.

## Consequences

- Two stacks build in one repository until CUTOVER; `make check` (Rust) and `make check-go` both must stay green.
- Developers need Go 1.27.5, golangci-lint and govulncheck locally for `make check-go`.
- CUTOVER later renames `resources/go-views` to `views`, deletes the Rust tree and merges `check-go` into `check`.
