# AGENTS.md — ActaZ Engineering & Agent Guide

> Single source of truth for all human engineers and AI coding agents working in `actaz`.

## 1. Mission & Objectives

**ActaZ** is a cloud legal ERP ("One Stop Shop") for Brazilian law firms, unifying:
1. **Institutional Website (`site`)** — digital presence, SEO, LGPD-compliant lead capture, in-browser AI chatbot, and links to the ERP, Client Portal, and WhatsApp assistant.
2. **ERP – CRM (`crm`)** — shared agenda & tasks, service funnel (Kanban, proposals, loss reasons), leads/clients, follow-ups, interaction logs, multichannel capture (WhatsApp, website chatbot, website form, client portal), lead distribution, and contract/document intake.
3. **ERP – Law / Jurídico (`law`)** — judicial & extrajudicial case dossiers, DJEN/DJE/Domicílio Judicial Eletrônico publication capture, sealed cases (*segredo de justiça*), deterministic procedural & substantive deadline engine, hearings & expert examinations (*perícias*), GED lifecycle, case-linked fees & billing (boleto/PIX), LLM agents with plan approval & RAG, vault, calculators, jurimetrics, and taxes.
4. **ERP – ADM / Administrativo (`adm`)** — accounts payable/receivable, cash flow & delinquency, bank reconciliation, bookkeeping, two-tier RBAC (Profiles + Permissions), LGPD/EOAB confidentiality controls, and management reports.

**Product Principles:**
- **Legal correctness over speed:** never guess statutory rules or deadline math.
- **Auditability:** append-only `activity_log` and full LLM tool/citation logging.
- **Privacy by default:** strict multi-tenant isolation, encryption of sealed-case data/credentials, LGPD minimization & consent.
- **pt-BR first-class UX:** code, comments, commits, issues, and docs are in **English**; all user-facing UI is in **Brazilian Portuguese (`pt-BR`)**, with dates `dd/MM/yyyy`, timezone `America/Sao_Paulo`, and currency `BRL`.

---

## 2. Framework Warning — Laravel for Rust (Beta)

ActaZ is built on **Laravel for Rust (`laravel-rust`)**, NOT Laravel PHP. There is no PHP, Composer, `artisan`, Eloquent, or Blade.

- **Always consult the official docs** (`https://laravel.com/rust/docs`) and the **installed Markdown docs** bundled with the crate before writing code. Locate the exact local docs path with:
  ```sh
  .agents/skills/writing-laravel-rust-apps/scripts/docs-path.sh
  ```
- **Always read and follow the project's built-in agent skills** under `.agents/skills/`:
  - `.agents/skills/writing-laravel-rust-apps/SKILL.md`
  - `.agents/skills/database-and-models/SKILL.md`
  - `.agents/skills/validation-and-input/SKILL.md`
  - `.agents/skills/auth-and-authorization/SKILL.md`
  - `.agents/skills/queues-and-workflows/SKILL.md`
  - `.agents/skills/testing-laravel-rust-apps/SKILL.md`
  - `.agents/skills/inertia-frontend/SKILL.md`
- **Pinned Version:** `laravel-rust = "=0.5.0"` in `Cargo.toml` with `Cargo.lock` committed and Rust `1.100.1` pinned in `rust-toolchain.toml`.
- **Upgrading Safely:** update `laravel-rust` in a dedicated PR, review the bundled `<docs>/documentation.md` diff, run `make check`, and document any breaking API changes in an ADR.

---

## 3. Architecture Map

```text
src/
  app.rs                # Application::configure(), migrations, auth, routing, middleware
  lib.rs                # Root of the crate `app`: jobs, listeners, http, routes, console, seeders, testing
  main.rs               # Entrypoint of the server, in the package `actaz-server`
  testing.rs            # Test application builder with refresh_database()
  config/               # Typed configuration structs (cors, database, services)
  console/              # Console commands & scheduler (src/console/mod.rs)
  events/               # Domain events
  mail/                 # Mail messages
  jobs/                 # Queued jobs; a job that a service dispatches lives with that service
  listeners/            # Event listeners (e.g. activity_log)
  http/
    handlers/           # Resource-oriented handlers grouped by area: crm/, law/, adm/, site/, shared/
    middleware/         # HandleInertiaRequests, ResolveFirm (tenancy), etc.
  models/               # Models, enums, #[policy], and factories in one file per model
  services/             # What the app does, shared by handlers, jobs and agents; external integrations behind traits
  support/              # Typed i18n/pt-BR helpers, money cents, tenancy scope helpers
crates/
  core/src/lib.rs       # Root of the crate `actaz-core`: config, events, mail, models, services, support (files in src/)
  server/               # Package of the server program, target/debug/app
  cli/                  # Small program that lets the `laravel` command start the server
database/
  migrations/           # Forward-only SQL/Rust migrations compiled via build.rs
  seeders/              # reference.rs: profiles, permissions, courts, everywhere; demo.rs: demo firm, only local and testing
resources/
  css/app.css           # Tailwind CSS v4 (@import "tailwindcss"; @theme)
  js/pages/             # Inertia React pages mapped by area: Erp/Crm/, Erp/Law/, Erp/Adm/, Site/
  js/layouts/           # Authenticated ERP shell & public site layout
  js/components/        # Shared UI components
  js/i18n/              # Typed pt-BR UI strings & formatters (dd/MM/yyyy, BRL)
tests/                  # #[laravel::test] HTTP feature tests & direct unit/job tests
docs/
  adr/                  # Architecture Decision Records
  domain/               # Module map, glossary, legal references
  design/               # Figma design notes & screenshots
  deploy.md             # Laravel Cloud deployment guide
  roadmap.md            # Milestones M0–M11 (live source: issue #77)
  owner-decisions.md    # Dated log of owner product decisions
```

**Layers, lowest first:** `support`, `config` → `models` → `events`, `mail` → `services` → `jobs`, `listeners` → `http` → `routes`, `console`, `seeders`, `app.rs`, `testing.rs`. A layer never uses a higher one (`scripts/check-layers.py`). Move the shared function down, or the caller up; see [ADR 0089](docs/adr/0089-layers-and-crates.md). Every `#[job]` needs a `name = "..."`: without one, the name stored in the queue follows the file.

**Critical Rust Module Rule:** Every new module MUST be declared in its parent `mod.rs`; a new folder in `src/` in `src/lib.rs` or, for a layer up to `services`, in `crates/core/src/lib.rs`. Missing `mod` declarations fail silently—jobs, listeners, routes, and commands in uncompiled files will never run.

**Two crates, one set of paths:** the layers up to `services` are the crate `actaz-core`, so an edit in `http`, `jobs` or `console` does not rebuild them. `crate::services::…` and `app::services::…` stay the paths to use everywhere. An item that a job, listener or handler uses must be `pub`, not `pub(crate)`. `tests/registration.rs` fails when a job, listener, command, schedule or config section is not registered. A new dependency goes in `[workspace.dependencies]` of the root `Cargo.toml` and then, as `<name>.workspace = true`, in the crate that uses it: `crates/core/Cargo.toml` for the layers up to `services`, the root for the others. A plain `cargo add` puts it in the wrong place.

**Tenancy Rule:** Every tenant-owned table has `firm_id BIGINT NOT NULL REFERENCES firms(id)`. Every tenant-owned query MUST scope by the resolved `Firm` (`CurrentFirm` extractor/middleware). Public website routes resolve `Firm` by host/domain with a config fallback (`ACTAZ_DEFAULT_FIRM_SLUG`) for local development.

**Inertia Page Mapping:** `inertia::render("Erp/Adm/Users", ...)` maps to `resources/js/pages/Erp/Adm/Users.tsx`.

**Rendering Mode:** with `INERTIA_SSR=true`, only the public websites are server-rendered, for SEO and first paint: the per-firm tenant site (`Site/*`) and ActaZ's own marketing site (`Marketing/*`, #210; never `.without_ssr()`). ERP, ADM, and auth pages are client-rendered: end every one of their `inertia::render(...)` calls with `.without_ssr()`.

**Public website of a firm:** pages, structured data, sitemap and assistant read only `services::public_site::PublicSite`, the published data of the firm of the host. Never write a firm's name, text or picture into the code, and leave out what a firm has not published. A new content route goes into the `require_public_website` group ([ADR 0091](docs/adr/0091-own-public-website.md)).

---

## 4. Domain Glossary (pt-BR → Code)

| Portuguese Legal Term | Code Name | Meaning |
| --- | --- | --- |
| Escritório / Sociedade | `Firm` | Tenant law firm |
| Perfil de Acesso | `Profile` | RBAC role (`Administrator`, `AutonomousLawyer`, `SupervisedLawyer`, `Collaborator`) |
| Permissão | `Permission` | Granular capability (`crm.contacts.view`, `adm.users.manage`, etc.) |
| Contato / Lead / Cliente | `Contact` | Person or entity (`type`: `lead` \| `client`; `source`: `website_form`, `website_chatbot`, `whatsapp`, `manual`) |
| Oportunidade / Etapa do funil | `Opportunity` / `FunnelStage` | One legal matter for a contact on the service funnel; firm-defined stages, structured `loss_reason` ([ADR 0023](docs/adr/0023-crm-opportunities-and-funnel.md)) |
| Follow-up | `FollowUp` | Internal reminder for the responsible lawyer to contact a lead, at most 3 per intake opportunity ([ADR 0024](docs/adr/0024-crm-follow-ups.md)) |
| Processo | `LegalCase` | Judicial or extrajudicial case dossier |
| Tarefa | `Task` | Work item shared across Agenda & Tasks |
| Prazo | `Deadline` | Procedural or substantive deadline |
| Prazo processual | `DeadlineKind::Procedural` | Business days per Art. 219 CPC, subject to local court holidays/suspensions |
| Prazo material / decadencial / prescricional | `DeadlineKind::Substantive` | Calendar days / statutory limitation period |
| Data de disponibilização | `availability_date` | Date a notice appears in the official gazette |
| Data de publicação / leitura | `publication_date` | Legal trigger date for counting procedural deadlines |
| Prazo interno | `soft_deadline` | Internal team target date prior to the fatal deadline |
| Prazo fatal | `fatal_deadline` | Statutory last day for filing |
| Publicação / Intimação | `Publication` / `Intimation` | Official court notice from DJEN, state DJE, or Domicílio Judicial Eletrônico |
| DJEN / DJE | `Djen` / `Dje` | Diário de Justiça Eletrônico Nacional / Estadual |
| Domicílio Judicial Eletrônico | `services::domicilio`, `DomicilioClient` | CNJ electronic court-service portal, followed per client company (#82, `docs/domain/domicilio.md`) |
| Segredo de justiça | `is_sealed` | Sealed case under Art. 189 CPC; restricted access & encrypted credentials |
| Honorários convencionados | `ContractedFee` | Agreed client fee (Art. 22, Law 8.906/1994) |
| Honorários de sucumbência | `SuccumbenceFee` | Fee awarded against the losing party |
| Arbitramento judicial | `CourtAssessedFee` | Fee set by the judge |
| Perícia | `ExpertExamination` | Court-ordered technical examination |
| GED | `DocumentManagement` | Gestão Eletrônica de Documentos (Law 12.682/2012, Decree 10.278/2020) |
| Cofre | `VaultDocument` | Firm-scoped encrypted documents with case/contact links and an append-only access log |
| Boleto / PIX | `Boleto` / `Pix` | Brazilian payment rails |
| OAB / EOAB | `OabRegistration` | Ordem dos Advogados do Brasil / Estatuto da OAB (Law 8.906/1994) |
| LGPD | `Lgpd` | Lei Geral de Proteção de Dados (Law 13.709/2018) |
| ICP-Brasil | `IcpBrasil` | Brazilian Public Key Infrastructure (A1/A3 digital certificates) |

---

## 5. Non-Negotiable Rules

1. **Tenant Isolation:** Every tenant-owned query MUST filter by `firm_id`. Never bypass `firm_id` scoping without an explicit, documented, and tested reason. Prefer `404` over `403` when cross-tenant isolation should not reveal record existence.
2. **Authorization & Input Validation:** Every `#[laravel::input]` struct MUST declare `#[validate(anyone)]`, `#[validate(authenticated)]`, or a `ValidatesRequest::authorize` hook. Every model with user access MUST have a `#[policy]` in its model file.
3. **Confidentiality & Sealed Cases:** Sealed-case data (`is_sealed = true`, Art. 189 CPC) and court credentials MUST be encrypted at rest and NEVER logged, sent to LLMs, or exposed in error messages.
4. **LGPD Compliance:** Enforce data minimization, purpose limitation, encryption of sensitive fields, retention policies, export/delete workflows, and explicit recorded consent for website leads.
5. **Deterministic Deadlines:** Deadlines MUST be computed by deterministic, unit-tested Rust code—NEVER by an LLM. Every change to deadline calculation logic requires tests citing the governing statutory rule (e.g., Art. 219 CPC).
6. **Agent Auditability & Human-in-the-Loop:** LLM outputs making legal claims MUST carry source citations and log inputs, model, and tool calls. Agents may propose; humans MUST approve anything filed in court, sent externally, or signed.
7. **Money & Secrets:** Store money as integer cents (`i64`) + ISO currency code (`BRL`), NEVER `f64`/`f32`. Never commit secrets, credentials, or real client data in code, fixtures, or issues.
8. **Design Fidelity:** Website changes MUST stay faithful to the Figma source of truth; any deviation requires an explicit note in `docs/design/website.md` and the PR.

---

## 6. How Agents Work Here

- **One GitHub issue at a time:** read the issue and linked ADRs first. If a change spans more than one module, post a brief implementation plan comment on the issue before editing code.
- **Branching & Commits:** branch from `main` as `type/issue-number-slug` (e.g., `feat/42-deadline-calculator`). Use Conventional Commits (`feat:`, `fix:`, `docs:`, `chore:`, `test:`, `refactor:`). Include `Closes #N` in the PR body.
- **Scope Discipline:** one issue → one PR. If scope expands, open a follow-up issue.
- **Tests First:** write tests first for domain logic; see §9 for when to run `make check`.
- **Documentation & ADRs:** update docs, glossary, and `AGENTS.md` when conventions change; write an ADR in `docs/adr/` for every architectural decision.
- **Legal Uncertainty:** if unsure about a Brazilian legal or procedural rule, don't guess: add the question to the open AI legal-review round in #81 (the owner sends it to Gemini). **Gemini's answers are the decisions** and are implemented as given; a lawyer reviews only the finished product, so no work waits on counsel. Until a question is answered, use the reading that gives the earlier fatal date and leave `TODO(legal)` as a pointer for that final review.
- **Migration Safety:** migrations are forward-only; never edit a migration that has already run in shared/production environments, and never force-push `main`.

---

## 7. Definition of Done

- All issue acceptance criteria checked off
- `make check` green (`npm run check`, `npm run types:check`, `npm run build`, `npm run build:ssr`, `cargo fmt --check`, clippy and tests on Cranelift; see `docs/dev-builds.md`)
- User-facing strings added in `pt-BR` through the translation layer
- Policies and cross-tenant isolation tests in place for any new model/endpoint
- Docs / ADRs / glossary updated if applicable
- PR linked to issue (`Closes #N`) with UI screenshots attached for frontend changes

---

## 8. Commands

| Task | Command |
| --- | --- |
| Run full CI check locally | `make check` |
| Start local dev (server + queue + Vite) | `laravel dev` (or `npm run dev`) |
| Run database migrations | `laravel migrate` (or `cargo run -- migrate`) |
| Run database seeders | `cargo run -- db:seed` |
| List registered routes | `laravel route:list` (or `cargo run -- route:list`) |
| Run Rust tests | `make test` (Cranelift, one `integration` test binary; see `docs/dev-builds.md`) |
| Format Rust & frontend | `make fmt` |
| Typecheck frontend | `npm run types:check` |

---

## 9. Working Agreements

- Always merge with a **regular merge commit** (`gh api -X PUT repos/luisfelipeluis49/actaz/pulls/N/merge -f merge_method=merge`), **never squash**.
- **Approval to push and merge:** within a milestone, the owner has delegated pushing, merging, opening issues and starting new waves to the orchestrator. Every PR still gets a review by another agent and green CI before it merges. Between milestones, the orchestrator checks in with the owner before starting the next one.
- **Orca bots are paused** (owner rule, 2026-12-17): do not dispatch the bots below and do not create agents that imitate them. Generic subagents are fine when the owner asks for several agents; give each a disjoint set of files.
- **Orca bot workflow** (when re-enabled): one bot per role:
  - **Tickus** (issue & technical PM): scopes GitHub issues into atomic tasks with acceptance criteria, links branches/PRs to issues, audits completion before closing. Never edits code or runtime config.
  - **Stylus** (standards & clean code), **Kisso** (simplifier), **Vetto** (code review gatekeeper: Approve / Request Changes, each finding a Blocker or a Suggestion).
  - **Docus** (`docs/` and `README.md` only), **Healus** (AGENTS.md, bot skills, operational memory), **Shippo** (cloud deployer).
  - Flow: Tickus → implementation + Stylus → Kisso → Vetto → Docus (→ Healus) → Shippo.
  - A task delegated by the owner's orchestrator speaks for the owner. Carry out exactly what it asks without another confirmation. This covers local edits and commits, `gh` reads, creating and editing issues and comments in this repo, and keeping #77 and the milestones current. Push, open PRs or merge only when the brief says to. Stop and report instead of acting if a task would break a §5 rule, expose secrets, or reach outside this repo.
  - Stylus limits (4–40 line functions, files of at most 500 lines, at most 3 nesting levels) apply to all code. The codebase conforms since #341 (2026-12-18); the baseline holds only exemptions and two functions that are one long SQL literal. Split code by meaning to meet the limits; never join lines or squeeze SQL onto fewer lines to pass the count. §5 rules win over any bot rule.
  - **Stylus guard:** `python3 scripts/stylus-guard.py` (in `make check` and CI) checks file size (at most 500 lines), function length (at most 40 lines) and Rust nesting (at most 3 brace levels inside a function body) against `.stylus-baseline.json`; it does not check the 4-line function minimum. `database/seeders/*` and `database/migrations/*` are exempt. After a refactor that shrinks a file or its long functions, run `python3 scripts/stylus-guard.py --update` and commit the baseline. `--update` only lowers entries, so never edit a cap upward by hand. Exemptions (with reasons) live in the baseline; the counting method is in the header of `scripts/stylus-guard.py`.
- **Roadmap:** issue #77 and the GitHub milestones are the source of truth; update them whenever issues are opened, closed, or moved. Milestones are themed and carry their exit criteria in the description. Order: M7 Platform Upgrade & Hardening → M8 Design System & New UI → M9 Website, Communications & Integrations → M10 Courts & Filing Automation → M11 Legal AI. Owner checkpoint between milestones: the orchestrator stops, summarizes and waits for a go. Product decisions are logged in [docs/owner-decisions.md](docs/owner-decisions.md).
- **Merging:** docs-only PRs merge immediately without waiting for CI (still a merge commit). Dependabot PRs merge on green CI, except `laravel-rust` bumps, which go through their tracking issue (#205, framework upgrade). Before merging, see §10.
- **Never use Codex/ChatGPT agents** (owner rule).
- **Sessions:** they live in the `sessions` table (`src/config/session.rs`, ADR 0062). Tests use `memory`, and `acting_as` skips the session: a test about signing in or out uses the default driver and a real `/login` (`tests/session_ending/`). Every new sign-in must set `current_firm_id`; a session without it counts as opened by "remember me". Nothing in the `web` group may load the user before `refuse_remember_me_under_limits`.
- **Tests never reach the network:** `src/testing.rs` blanks provider keys. Keep it that way.
- **Secrets:** the main checkout's `.env` holds real API keys. Agents never read or print any `.env`.
- **Node:** `nvm use 24.15.0`.
- **Local pgvector:** role `luis` is not a superuser, so it can't `CREATE EXTENSION`. The owner creates `vector` as `postgres` in `template1` and in the test databases.
- For **parallel builds**, every worktree builds into its own `target/` (no shared build dir, so no lock waiting). `make` sets `RUSTC_WRAPPER=kache` when kache is installed, so a new worktree reuses compiled crates. Watch the machine: one cold build peaks around 7 GB RAM and each `target/` takes 4–9 GB, so compile at most two worktrees at once and delete `target/` when removing a worktree.
  - `DATABASE_URL=postgres://luis@localhost/actaz_wt_<n>?host=/var/run/postgresql` and `RUST_TEST_THREADS=3`
  - Agents must leave the `actaz` database and port 8000 alone.
- **Never build with LLVM in dev** (owner rule, 2026-12-17): use `make test`/`make check` (Cranelift). LLVM is for milestone releases only.
- The owner adds **API keys** to `.env`; follow the Secrets rule above and §5 for commits.
- Run **only the relevant tests** while iterating. Run `make check` once before opening the PR (§7).
- For the **local app**, run `make dev-build` first (`cargo test` and `make test` do not build the program), then `./target/debug/app migrate` followed by `./target/debug/app db:seed` (use `$CARGO_TARGET_DIR/debug/app` with a custom target directory). Use `db:seed --force` on deploy.
  - The local demo password is `password` for `admin@gammarogoncalves.com.br`, `autonomo@gammarogoncalves.com.br`, `supervisionado@gammarogoncalves.com.br`, and `colaborador@gammarogoncalves.com.br`.
  - Give UI changes a quick browser check with axe for WCAG 2.1 AA.
- For **legal review** (§6), collect the questions in a Portuguese Gemini prompt asking for code-ready rules and hand-checked date examples. Verify Gemini's citations against official sources and its date examples against court holidays. Bump `rule_version` for each deadline rule change ([ADR 0011](docs/adr/0011-deterministic-deadline-engine.md)).

---

## 10. Recurring Pitfalls (review findings)

Every implementer and Vetto must check these.

**Concurrency and data**
- `Box::pin` large futures (stack overflow in tests).
- Postgres GUC `set_config` only inside a transaction.
- Migration timestamp prefixes are unique.
- Concurrent edits: `FOR UPDATE` plus revision checks. Job claims are atomic.
- Never double `AT TIME ZONE`.
- Reject replays of terminal states.
- A write that must not happen twice runs in `db::transaction` or has a unique key: after a lost connection, the framework sends a query outside a transaction again (ADR 0092). A unique key stops the double, but the repeat then looks as if somebody else had done the work: log it or let a sweep find it, never end in silence.
- A route that reads its form with `secure_upload` gets `limit_secure_upload(<MB>)`, not `LimitUploads`. Otherwise every file above 2 MB is refused.

**Privacy and security**
- Every new encrypted column is covered by `sealed:rotate-keys`.
- Every new personal-data table is covered by erasure, contact merge, LGPD export and member removal, and by the drop list in `tests/contact_consent_migration.rs`.
- Exports go through `export_guard` with CSV formula neutralisation.
- Cross-tenant or forbidden resources return a uniform 404.
- Never edit `tests/sealed_cases.rs`. Changes to `llm_path_guard` are additive only. `src/services/agents/` stays at exactly 2 files.

**Merging**
- Before merging, verify local `HEAD` equals the PR `headRefOid`.
- Never commit a changed `name` field in `package-lock.json`.
- Conflict hotspots: `src/routes/web.rs`, `resources/js/layouts/ErpLayout.tsx`, `src/http/handlers/law/mod.rs`, `member_removal.rs`, `Cases/Show.tsx`, and the `docs/domain` module map, retention and ropa. Keep both sides, then run `cargo fmt`.
