# ActaZ

**ActaZ** is a cloud legal ERP ("One Stop Shop") for Brazilian law firms, unifying the firm's institutional digital presence, **CRM**, **Law (Jurídico)**, and **Administration (ADM)** in a single full-stack **Laravel for Rust** (`laravel-rust`) binary with an **Inertia v3 + React + TypeScript + Tailwind CSS v4** frontend.

## Prerequisites

- **Rust** `1.100.1` (pinned via `rust-toolchain.toml`) plus the dev nightly with Cranelift: `rustup toolchain install nightly-2026-11-13 --component rustc-codegen-cranelift-preview clippy`
- **kache** (optional, shares compiled crates between worktrees): see [docs/dev-builds.md](./docs/dev-builds.md)
- **Node.js** LTS (`>= 22.18` / `24.x`) + `npm`
- **PostgreSQL** (`>= 16`, local user with `CREATEDB`), with `max_locks_per_transaction = 512` (set once as a superuser with `ALTER SYSTEM`, then restart). Parallel tests fail with "out of shared memory" without it.
- **Laravel CLI** (`curl -fsSL https://laravel.com/install.sh | sh`)

## Running Locally

```sh
cp .env.example .env
# Set DATABASE_URL in .env and generate APP_KEY if needed
npm install
laravel migrate
cargo run -- db:seed
laravel dev
```

Visit `http://127.0.0.1:8000`. With `APP_ENV=local`, the seeder creates a demo firm and users such as `admin@gammarogoncalves.com.br`, with password `password`.

### Seeding after migrations

Permissions and their grants to the access profiles come from the seeder (`database/seeders/reference.rs`), not from migrations. **After pulling or deploying changes that add permissions, run the seeder again**, locally and in every environment:

```sh
cargo run -- db:seed                 # local
./target/release/app db:seed --force # deployed environments, after `migrate --force`
```

The seeder is idempotent: it skips records that already exist. Until it runs, users don't hold the new permissions and get 403 on those pages. For example, after the Agenda & Tarefas module (#26), every agenda page returns 403 until `agenda.view` and `agenda.manage` are seeded.

The demo firm and its users (`database/seeders/demo.rs`) are created only with `APP_ENV=local` or `testing`. Everywhere else, create a firm with `firm:create`; see [docs/deploy.md](./docs/deploy.md#first-start-of-a-new-server-486).

The seeder doesn't update existing rows. If seeded content changes, such as the demo firm's FAQ, update existing databases by hand or with a migration.

## Building and Testing

Dev builds, tests and clippy use the **Cranelift** backend on a pinned nightly. LLVM is used only for releases (`make release`, the `release.yml` workflow on `milestone-*`/`v*` tags). Details and measured numbers: [docs/dev-builds.md](./docs/dev-builds.md).

```sh
make test        # all tests, one integration binary, Cranelift
make dev-run     # run the app with a Cranelift build
make check       # the full CI verification suite
make release     # LLVM: tests + optimized binary (milestone releases only)
```

All integration tests live in one binary: a new `tests/<name>.rs` must be declared in `tests/main.rs` and in one file of `tests/areas/` (`scripts/check-test-modules.py` fails CI otherwise).

## Documentation

- [AGENTS.md](./AGENTS.md) — Single source of truth for engineers and AI agents (architecture, domain glossary, non-negotiable rules, commands)
- [docs/adr/](./docs/adr/) — Architecture Decision Records
- [docs/domain/](./docs/domain/) — Module map, legal glossary, and Brazilian statutory references
- [docs/design/website.md](./docs/design/website.md) — Institutional website design status and Figma reference
- [docs/dev-builds.md](./docs/dev-builds.md) — Cranelift dev builds, kache, test layout and build numbers
- [docs/deploy.md](./docs/deploy.md) — Deployment on one Linux server
- [docs/owner-decisions.md](./docs/owner-decisions.md) — Dated log of owner product decisions
- [docs/roadmap.md](./docs/roadmap.md) — Milestones M0–M11 (live source: issue #77)

## How Work Is Organized

- The roadmap is issue [#77](https://github.com/luisfelipeluis49/actaz/issues/77); GitHub milestones are themed and list their exit criteria in the description.
- [AGENTS.md](./AGENTS.md) holds all rules, including the recurring review pitfalls (§10).
- Orca bots (Tickus → implementation + Stylus → Kisso → Vetto → Docus (→ Healus) → Shippo) are paused since 2026-12-17; see AGENTS.md §9.
- Style limits (files ≤500 lines, functions ≤40 lines, Rust nesting ≤3 levels) are enforced by `scripts/stylus-guard.py` in `make check` and CI.

## Branch & Merge Rules

- All work goes through Pull Requests targeting `main` — direct pushes to `main` are prohibited after initial bootstrap.
- Every PR must pass the full GitHub Actions CI pipeline (`make check` equivalent + release build).
- Merge with a regular merge commit, never squash; PR descriptions must reference and close their tracking issue (`Closes #N`).
