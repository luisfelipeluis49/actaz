# ADR 0077: Cranelift dev builds, and reverting the Go migration

- **Status:** Accepted
- **Date:** 2026-12-17
- **Issue:** [#258](https://github.com/luisfelipeluis49/actaz/issues/258) (closed, not planned)
- **Supersedes:** the Go-migration ADR 0077 "Laravel for Go toolchain" (tag `go-final`, never merged into the Rust tree)

## Context

The Go migration was started because Rust builds were too slow and too heavy for several agents working in parallel. Measured on the Rust tree: 92 integration-test binaries of 350–490 MB each, a 172 GB shared build directory, about 21 minutes for a cold build and test run, and a shared build lock that made a second worktree wait.

## Decision

- Revert the migration. ActaZ stays on `laravel-rust` ([ADR 0002](0002-stack-and-pinned-laravel-rust.md), [ADR 0074](0074-laravel-rust-0-3-0-upgrade.md)). The Go code is kept at tag `go-final`.
- Dev builds, tests, clippy and CI use the Cranelift backend on a pinned nightly (`.cargo/cranelift.toml`). LLVM is used only for milestone releases (`make release`, `.github/workflows/release.yml`).
- All integration tests are one binary (`tests/main.rs`); `scripts/check-test-modules.py` keeps it complete.
- Each worktree has its own `target/`; kache (`RUSTC_WRAPPER`) shares compiled crates.

## Consequences

- Cold build and test run: about 4 minutes; build dir about 7 GB per worktree. Numbers and limits in [docs/dev-builds.md](../dev-builds.md).
- Cranelift cannot catch panics: a panic aborts the test run or the dev server. Code must return errors instead of panicking.
- A few crates use portable (soft) backends under Cranelift because of missing SIMD intrinsics.
- Clippy runs on the pinned nightly, so it can flag things stable would not.
- PostgreSQL needs `max_locks_per_transaction = 512` for parallel test-slot rebuilds.
