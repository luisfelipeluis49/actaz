# Go development

Go port of ActaZ on `go.laravel.com v0.3.0` ([ADR 0077](../adr/0077-laravel-go-toolchain.md)). The Rust app is the oracle until CUTOVER: `make check` for Rust, `make check-go` for Go.

## Setup (no sudo)

```sh
# Go 1.27.5 from the official tarball; verify the sha256 listed at https://go.dev/dl/
cd "$(mktemp -d)" && curl -sSLO https://go.dev/dl/go1.27.5.linux-amd64.tar.gz
mkdir -p ~/.local/go-1.27.5.tmp && tar -C ~/.local/go-1.27.5.tmp -xzf go1.27.5.linux-amd64.tar.gz
mv ~/.local/go-1.27.5.tmp/go ~/.local/go-1.27.5 && rmdir ~/.local/go-1.27.5.tmp
export GOROOT=$HOME/.local/go-1.27.5 PATH=$HOME/.local/go-1.27.5/bin:$HOME/go/bin:$PATH GOTOOLCHAIN=local

make tools-go    # golangci-lint and govulncheck at the versions pinned in the Makefile
```

A Go older than 1.27 also works: the `toolchain` line in `go.mod` makes it download go1.27.5.

## Tests

The harness (factories, auth, contract assertions, the security matrix) is documented in [go-testing.md](go-testing.md).

Tests need PostgreSQL and a role with `CREATEDB`; they build `<db>_test_<n>` copies and never touch the database `DATABASE_URL` names. Use a private database, never `actaz`:

```sh
createdb actaz_go_<n>
export DATABASE_URL='postgres://<you>@localhost/actaz_go_<n>?host=/var/run/postgresql'
```

`make check-go` refuses a shell `DATABASE_URL` whose database is `actaz` (outside CI; `scripts/guard-go-database.sh`). It cannot see a URL that only lives in `.env`, so keep `actaz` out of `.env` too.

Never read or print `.env`; the framework loads it itself and a shell `DATABASE_URL` wins. Run the app on a spare port (`SERVER_PORT=18099`; 8000 is the owner's) with any `APP_KEY=base64:<32 random bytes>`. The framework's health route is `GET /up`.

## Conventions

- Framework docs: `.agents/skills/writing-laravel-go-apps/scripts/docs-path.sh`. Skills `writing-`, `testing-` and `upgrading-laravel-go` are in `.agents/skills/`; the generically named Rust skills keep their Rust content until their Go versions are ported.
- New code obeys the Stylus limits from the first commit (Go has no baseline entries).
- Every Go PR is reviewed against the [Go security checklist](go-security-checklist.md).
- The framework scans nothing: a job, listener, command or feature must be listed in `bootstrap.Options`.

## Bootstrap (F2)

- **Config:** `config/` (package `config`, imported as `appconfig`; `go.laravel.com/config` is always `fw`) holds the ActaZ settings; `services.From(r).Settings` reads them. App, database and session settings stay with the framework (`APP_*`, `DATABASE_URL`, `SESSION_*`). Provider keys default to blank, and `tests/tests.go` blanks them again so no test reaches a provider.
- **Inertia:** `inertia.Middleware` is appended to the `web` group in `bootstrap/middleware.go`; shared props live in `http/shared`, typed pages in `http/pages`. Render with `pages.Render(r, page)`: it calls `inertia.WithoutSSR` for everything but `Site/*`, the Go form of `.without_ssr()`.
- **Views and assets:** the root view is `resources/go-views/app.html`, embedded in the binary; CUTOVER moves it over `resources/views/app.html`. `public/` and `public/build/` are served from disk by the framework (`go build` embeds views only), so deploy `public/` next to the binary. Restart after `npm run build`: the manifest is read once outside debug mode. Build with Node 22.18+ or 24 (`npm ci` first on a fresh worktree).
- **Debug mode reads `resources/views` from disk**, which still holds the Rust template. Run the Go app and its tests with `APP_DEBUG=false` until CUTOVER (`tests/tests.go` does).
- **Validation errors:** `r.Validate` plus `web.Fail`, or `web.Invalid(field, message)`, already produce both contract shapes: an Inertia visit gets a redirect back and `props.errors = {field: "first message"}`; a JSON request gets `422 {message, errors: {field: [..]}}`. `tests/feature/validation_test.go` pins both. Flash: `web.Redirect(..).With("status", text)` reaches the next page as the `status` prop, as in Rust.
- **Run by hand:** `APP_ENV=local APP_DEBUG=false SERVER_PORT=18262 APP_KEY=base64:<32 bytes> DATABASE_URL=<private db> go run . serve`.

### Gaps against laravel-go v0.3.0

- CORS `max_age: 0s` cannot be expressed (`MaxAge` zero means the browser default).
- Debug mode ignores the embedded `Views` when `resources/views` exists (see above).
- No `locale` shared prop: the contract has none. `firm`, `stagnation_alerts` and `publication_ops` are page props in Rust, not shared props.
- `sharedProps` and `head` in the page object come from the framework; the key order differs from Rust (Go sorts keys).
- The public site is the SITE port (`docs/migration/site-gaps.md`): `Site/*` pages carry the resolved `siteTheme` and the firm's `publicIdentity`, and the canonical origin comes from the framework's `App.URL` (`APP_URL`, default `http://localhost`, Rust `http://localhost:8000`; it is the only APP_URL reader, so `Signatures` has no copy and the ZapSign callback URL must use `App.URL` too) with the same `is_trusted_domain` check as Rust. `TrustHosts` is set to `*` because every firm's own domain reaches the app; tenancy answers an unknown host with 404.
- Inertia flash (`inertia.Flash`, the Rust `toast` and `intake_pending_items`) arrives in the page's `flash` field, not in props; `tests/feature/validation_test.go` pins it.

## Migrations and schema diff

`migrations.All` holds the baseline cut from `docs/migration/contract/schema.sql` ([schema-diff.md](schema-diff.md)). Run them with a built app from a directory with no `.env`: `DATABASE_URL=... ./actaz migrate:fresh --force`. `scripts/migration/schema_diff.sh` proves the result still matches the snapshot. The `vector` extension must exist (the owner creates it in `template1`). `go test ./database/...` migrates private scratch databases next to `DATABASE_URL`'s.

## Seeders, auth and tenancy (F4a)

- **Seeders** (`database/seeders/`, order in `seeders.go`): firm, finance categories, profiles, permissions (58, data generated from `seeds.md`), grants (119), demo users, demo opportunity, court calendar (`court_calendar.json`, exported from the Rust-seeded oracle database), stagnation rule, intake checklists. All are additive: they look up the natural key and never update, so a second `db:seed` changes nothing and edits survive. Demo users and the `password` demo password exist only when `APP_ENV` is `local` or `testing`; the demo opportunity only in `local`; the demo firm's public site identity only in `local`/`testing`. Per-firm rows (funnel stages, rate bands, tax profile) come from the database triggers.
- **Auth:** `handlers/sessions` (login with the Rust messages, `login_attempts` lockout in `support/loginlock`, logout), bcrypt hashes of the Rust app (`$2y$`, `$2b$`) verify unchanged. A user with 2FA enabled is refused (no second factor yet).
- **Tenancy:** `support/tenancy.ActiveMember` (web group, after `auth.Session`) resolves the membership, firm and permission keys; `tenancy.InFirm`/`InCurrentFirm` scope ID lookups by `firm_id`; `tenancy.PublicFirm` resolves by host with the `ACTAZ_DEFAULT_FIRM_SLUG` fallback only in local/testing. Policies in `policies/`: 403 for a missing permission, 404 for another firm's record.
- **Tests in one test:** create only one `tests.New` client per test; a second one blocks on the first one's transaction. Use `client.NewBrowser()` for a second visitor (`firm.Guest()`).

### Known gaps after F4a (owned by M-PLATFORM)

- **2FA:** a user with two-factor authentication enabled **cannot sign in** until the 2FA wave ships. The login refuses them with a clear message instead of skipping the second factor.
- **Session policy:** no idle timeout or maximum session age yet; the session lasts what the framework session config says.
- **`/adm/users`:** the users administration page does not exist yet. Only the suspend and resume actions (`POST /adm/users/{member_id}/suspender` and `/reativar`) are ported; they serialize on the firm row (`support/team`) so the last manager is never suspended.
- **Access tokens:** suspension ends the web session at once; API access tokens arrive with their wave.

### Tests that need committed rows

`tests.New` runs each test in one rolled-back transaction, so two goroutines cannot share its data. `tests/feature/team_concurrency_test.go` shows the pattern for a real concurrency test: create rows with `db.Outside(client.Context())`, run the goroutines, and delete the rows in `t.Cleanup` (with `context.WithoutCancel`, as the test context is cancelled by then).

## Crypto and activity log (F4b)

See [crypto-parity.md](crypto-parity.md): the cipher facts the deployment must confirm, the Vault envelope, blind indexes, `sealed:rotate-keys` and the golden vectors (`scripts/migration/crypto-vectors`). A new encrypted column goes in `support/sealed.Columns`; the registry test fails otherwise.
