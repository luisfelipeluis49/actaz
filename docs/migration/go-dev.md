# Go development quick reference

Go port of ActaZ on laravel-go `go.laravel.com v0.3.0` ([ADR 0077](../adr/0077-laravel-go-toolchain.md)). The Rust app is still the oracle: use `make check` for Rust, `make check-go` for Go.

## One-time setup

Go 1.27.5, golangci-lint v2.16.0 and govulncheck v1.11.0: see "Local toolchain setup" in the ADR. Then:

```sh
nvm use 24.15.0 && npm ci
createdb actaz_go_<n>        # a private database; never use `actaz`
export DATABASE_URL='postgres://<you>@localhost/actaz_go_<n>?host=/var/run/postgresql'
```

The role needs `CREATEDB`: tests build `actaz_go_<n>_test_<k>` copies. Never read or print `.env`; the framework loads it by itself and a shell `DATABASE_URL` wins over it.

## Commands

| Task | Command |
| --- | --- |
| Whole Go gate | `make check-go` |
| Format (check) | `find . \( -path ./node_modules -o -path ./target \) -prune -o -name '*.go' -print \| xargs gofmt -l` |
| Lint | `golangci-lint run` (config `.golangci.yml`) |
| Vet | `go vet ./...` |
| Vulnerabilities | `govulncheck ./...` |
| Tests | `go test -race ./...` (needs `DATABASE_URL` and gcc) |
| File size and function length | `python3 scripts/stylus-guard.py` (Rust, TS and Go) |
| Run the app | `APP_KEY=... SERVER_PORT=18099 go run .` (port 8000 belongs to the owner) |
| Health | `GET /up` (framework), `GET /api/health` |
| Framework docs | `.agents/skills/writing-laravel-go-apps/scripts/docs-path.sh` |

`APP_KEY` can be any `base64:` 32-byte value for a throwaway run, for example `base64:$(head -c32 /dev/urandom | base64)`.

## Conventions

- Module path `github.com/luisfelipeluis49/actaz`; read `app/...` imports in framework docs and skills accordingly.
- Skills: `.agents/skills/writing-laravel-go-apps`, `testing-laravel-go-apps`, `upgrading-laravel-go`. The generically named Rust skills (`database-and-models`, `auth-and-authorization`, ...) keep their Rust content until their Go versions are ported in later waves.
- New code obeys the Stylus limits from the first commit: files at most 500 lines, functions at most 20 lines. Go has no baseline entries.
- Every package that holds routes, jobs, listeners, commands or features must be listed in `bootstrap.Options` (the framework scans nothing).
