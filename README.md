# ActaZ

**ActaZ** is a cloud legal ERP ("One Stop Shop") for Brazilian law firms, unifying the firm's institutional digital presence, **CRM**, **Law (Jurídico)**, and **Administration (ADM)** in a single full-stack **Laravel for Rust** (`laravel-rust`) binary with an **Inertia v3 + React + TypeScript + Tailwind CSS v4** frontend.

## Prerequisites

- **Rust** `1.100.1` (pinned via `rust-toolchain.toml`)
- **Node.js** LTS (`>= 22.18` / `24.x`) + `npm`
- **PostgreSQL** (`>= 16`, local user with `CREATEDB`)
- **Laravel CLI** (`curl -fsSL https://laravel.com/install.sh | sh`)

## Running Locally

```sh
cp .env.example .env
# Set DATABASE_URL in .env and generate APP_KEY if needed
npm install
laravel migrate
laravel dev
```

Visit `http://127.0.0.1:8000`.

To run the full CI verification suite locally:

```sh
make check
```

## Documentation

- [AGENTS.md](./AGENTS.md) — Single source of truth for engineers and AI agents (architecture, domain glossary, non-negotiable rules, commands)
- [docs/adr/](./docs/adr/) — Architecture Decision Records
- [docs/domain/](./docs/domain/) — Module map, legal glossary, and Brazilian statutory references
- [docs/design/website.md](./docs/design/website.md) — Institutional website design status and Figma reference
- [docs/deploy.md](./docs/deploy.md) — Laravel Cloud deployment guide
- [docs/roadmap.md](./docs/roadmap.md) — Milestones M0–M6

## Branch & Merge Rules

- All work goes through Pull Requests targeting `main` — direct pushes to `main` are prohibited after initial bootstrap.
- Every PR must pass the full GitHub Actions CI pipeline (`make check` equivalent + release build).
- Squash merge is required; PR descriptions must reference and close their tracking issue (`Closes #N`).
