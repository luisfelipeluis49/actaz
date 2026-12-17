# Dev and release builds (Cranelift, LLVM, kache)

| Where | Backend | Toolchain | Cache |
|---|---|---|---|
| Local dev (`make dev-*`) and the CI `Rust test` job | Cranelift | `nightly-2026-11-13` | kache |
| CI `Rust lint` job (fmt, clippy) | none (no codegen) | `1.100.1` stable | kache |
| Releases: `release.yml` on a `milestone-*` or `v*` tag, or by hand; `make release` locally | LLVM | `1.100.1` stable | kache |

Cranelift compiles faster and emits slower code. It is for iteration only, never for what ships. The LLVM workflow runs the same tests again, so a Cranelift-only difference cannot reach a milestone release.

Cranelift is opt-in per command through `.cargo/cranelift.toml` (passed with `--config`). `Cargo.toml`, `rust-toolchain.toml` and plain `cargo` commands stay on stable LLVM.

## Setup

```sh
rustup toolchain install nightly-2026-11-13 --component rustc-codegen-cranelift-preview
cargo install kache --locked   # needs Rust 1.95+
kache init                     # review the preview, then apply; open a new terminal
kache doctor --probe

make dev-build   # cargo build with Cranelift
make dev-test    # cargo test with Cranelift
make release     # LLVM test + release build
```

`kache init` sets `RUSTC_WRAPPER`. Cache keys include the toolchain and codegen flags, so Cranelift and LLVM outputs never collide. Use `kache explain` to see why a build missed.

## Releasing a milestone

```sh
git tag milestone-m7 && git push origin milestone-m7
```

`release.yml` runs the tests and `cargo build --release --locked` with LLVM and uploads `app` as a workflow artifact.

## Bumping the nightly

Change `nightly-2026-11-13` in `Makefile`, `ci.yml` and this file together. Keep it pinned: nightly can break Cranelift on any day.

## Known limits

- Only the `app` crate is compiled by Cranelift. Third-party dependencies stay on LLVM (`[profile.dev.package."*"]` in `.cargo/cranelift.toml`). Reasons seen on this code base: `zmij` (serde_json's float formatter) calls `_mm_mulhi_epu16`, which Cranelift does not implement (rustc_codegen_cranelift#171) and aborts the process on the first `f32` serialization; with the other dependencies on Cranelift the agent, RAG and document-validation tests failed with no message. kache caches the dependencies, so this costs little after the first build.
- Cranelift is less tested than LLVM and slower at run time. A test that passes on Cranelift but fails on LLVM (or the reverse) is caught by `release.yml`.
- A Cranelift-only failure is a tooling problem, not a product bug: reproduce it with `cargo test` (LLVM) before changing code.
