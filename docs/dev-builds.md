# Dev builds and tests (Cranelift, one test binary, kache)

Everything you build while developing, and everything CI builds for a pull request, uses Cranelift on the pinned nightly `nightly-2026-11-13`. LLVM (stable `1.100.1`) is used only by `release.yml` and `make release`, when a milestone is ready.

| Where | Command | Backend |
|---|---|---|
| Local | `make test`, `make check`, `make dev-build`, `make dev-run` | Cranelift |
| CI `Rust lint` (fmt, clippy) and `Rust test` | see `ci.yml` | Cranelift (rustfmt does no codegen) |
| Milestone release (`milestone-*` or `v*` tag, or by hand), `make release` | see `release.yml` | LLVM |

## Setup

```sh
rustup toolchain install nightly-2026-11-13 --component rustc-codegen-cranelift-preview --component clippy
cargo install kache --locked && kache init && kache doctor --probe   # optional locally, used in CI
```

PostgreSQL for tests needs a larger lock table: run once as a superuser, then restart PostgreSQL.

```sql
ALTER SYSTEM SET max_locks_per_transaction = 512;
```

After every recompile the test harness rebuilds each parallel test database copy (dropping about 400 tables per copy). With the default of 64, the first parallel tests fail with `out of shared memory`. CI applies the same setting in the workflow.

## One integration-test binary

All files in `tests/` are modules of one test target, `integration` (`tests/main.rs`, `autotests = false` in `Cargo.toml`). Before, each of the 92 files was its own binary that linked the whole application (350 to 490 MB each, about 35 GB per build).

- Run one file: `cargo +nightly-2026-11-13 --config .cargo/cranelift.toml test --test integration agenda::`
- Run one test: add its name after the module, e.g. `agenda::the_board_requires_agenda_view`.
- A new test file needs a `mod <file>;` line in `tests/main.rs`. Shared helpers live in `tests/common/` and are declared once there; use them with `use crate::common::<helper>;`.

## Measured on this machine (16 cores, 31 GB RAM, 2026-12-17)

| | Before: 92 test binaries | After: one test binary |
|---|---|---|
| Cold `cargo test --no-run` | 20 min 43 s | 4 min 12 s, 7.3 GB peak RAM |
| Rebuild after a one-line change in `src/` | not measured | 1 min 14 s to 1 min 30 s, 4.0 to 4.7 GB peak RAM |
| Build directory size | 172 GB (accumulated across worktrees and toolchains) | 6.6 GB |
| Full test run (1276 tests) | about 21 min including the build | 2 to 4 min |
| `clippy --all-targets` (warm) | not measured | 32 s |

## Cranelift limits that matter here

- **Panics abort.** The rustup Cranelift component ships without unwinding support (rustc_codegen_cranelift#1567), so `catch_unwind` does not catch. Code that depends on a caught panic behaves differently in dev than in a release. Tests must not depend on it either: the test-only `NoNetworkGeminiTransport` returns a network error instead of panicking for this reason. A handler panic kills the dev server instead of returning a 500.
- **Some SIMD intrinsics are missing** (rustc_codegen_cranelift#171). `zmij` (serde_json's float formatter) is built with `--cfg miri`, which selects its portable path; see `.cargo/cranelift.toml`.
- A test that fails only under Cranelift is a tooling problem until shown otherwise. `release.yml` runs the whole suite on LLVM before each milestone release.

## Bumping the nightly

Change `nightly-2026-11-13` in `Makefile`, `.github/workflows/ci.yml` and this file together, and run `make check`.
