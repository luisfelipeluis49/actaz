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

Tests need PostgreSQL and a role with `CREATEDB`; they build `<db>_test_<n>` copies and never touch the database `DATABASE_URL` names. Use a private database, never `actaz`:

```sh
createdb actaz_go_<n>
export DATABASE_URL='postgres://<you>@localhost/actaz_go_<n>?host=/var/run/postgresql'
```

Never read or print `.env`; the framework loads it itself and a shell `DATABASE_URL` wins. Run the app on a spare port (`SERVER_PORT=18099`; 8000 is the owner's) with any `APP_KEY=base64:<32 random bytes>`. The framework's health route is `GET /up`.

## Conventions

- Framework docs: `.agents/skills/writing-laravel-go-apps/scripts/docs-path.sh`. Skills `writing-`, `testing-` and `upgrading-laravel-go` are in `.agents/skills/`; the generically named Rust skills keep their Rust content until their Go versions are ported.
- New code obeys the Stylus limits from the first commit (Go has no baseline entries).
- The framework scans nothing: a job, listener, command or feature must be listed in `bootstrap.Options`.

## Migrations and schema diff

`migrations.All` holds the baseline cut from `docs/migration/contract/schema.sql` ([schema-diff.md](schema-diff.md)). Run them with a built app from a directory with no `.env`: `DATABASE_URL=... ./actaz migrate:fresh --force`. `scripts/migration/schema_diff.sh` proves the result still matches the snapshot. The `vector` extension must exist (the owner creates it in `template1`). `go test ./database/...` migrates private scratch databases next to `DATABASE_URL`'s.
