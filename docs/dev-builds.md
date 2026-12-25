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
# kache, prebuilt (no LLVM build needed): verify the .sha256 next to the archive
gh release download -R kunobi-ninja/kache -p 'kache-x86_64-unknown-linux-musl.tar.gz*'
sha256sum -c kache-x86_64-unknown-linux-musl.tar.gz.sha256 && tar -xzf kache-x86_64-unknown-linux-musl.tar.gz
install -m755 kache kache-engine ~/.local/bin/ && kache doctor --probe
```

The Makefile sets `RUSTC_WRAPPER=kache` for this project when `kache` is on the `PATH`; no `kache init` (which edits the global Cargo config) is needed.

PostgreSQL for tests needs a larger lock table: run once as a superuser, then restart PostgreSQL.

```sql
ALTER SYSTEM SET max_locks_per_transaction = 512;
```

After every recompile the test harness rebuilds each parallel test database copy (dropping about 400 tables per copy). With the default of 64, the first parallel tests fail with `out of shared memory`. CI applies the same setting in the workflow.

## Parallel agents and worktrees

Each worktree builds in its own `target/`. The old shared `build-dir` made a second worktree wait on the first one's lock ("Blocking waiting for file lock on build directory") and grew to 172 GB. kache shares compiled crates between worktrees: a fresh worktree restored 514 of 520 crates (98.8%) from the cache. On ext4 kache copies or hardlinks instead of cloning, so each worktree's `target/` is about 3.6 GB.

What kache cannot share is the crate being edited and the crates above it. Two agents editing at once both pay that, and the 16 cores are the limit: with one single crate, two builds in parallel took 182 s and 223 s, about the same as one after the other.

## Two crates

The code in `src/` is two crates ([ADR 0089](adr/0089-layers-and-crates.md)): `actaz-core` (`config`, `events`, `mail`, `models`, `services`, `support`) and `app` (everything above). An edit in a handler, job, listener, route or command does not compile `actaz-core` again. The server program is in a package of its own, so tests do not build it.

One line changed, then `cargo test --test filing --no-run` with four jobs. Measured on 2026-12-23, in this order in each column. Other agents were building too, so CPU time and bytes written say more than the clock:

| Edit | One crate (load 33 to 49) | Two crates (load 27 to 38) | Two crates, final layout (load 8 to 12) |
|---|---|---|---|
| handler, 1st | 373 s, 281 s CPU, 3.7 GB | 97 s, 113 s CPU, 1.6 GB | 68 s, 28 s CPU, 1.5 GB |
| service, 1st | 123 s, 43 s CPU, 3.2 GB | 206 s, 195 s CPU, 3.2 GB | 113 s, 25 s CPU, 2.7 GB |
| handler, 2nd | 153 s, 54 s CPU, 3.2 GB | **84 s, 19 s CPU, 1.4 GB** | 35 s, 14 s CPU, 1.4 GB |
| service, 2nd | 134 s, 46 s CPU, 3.1 GB | **110 s, 38 s CPU, 2.7 GB** | 75 s, 24 s CPU, 2.7 GB |

- CPU is user time. Compare the first two columns; the last one ran on a quieter machine and shows only that the small `actaz` program adds nothing to the bytes written.
- The first edit of a crate in a worktree is slow (373 s, 97 s and 206 s above), probably because rustc has no incremental state for it yet.
- rustc needed 2.8 GB for a handler edit instead of 6.0 GB, and 3.5 GB for a service edit instead of 4.8 GB.
- kache gives a fresh worktree `actaz-core` when its sources are the same and a build without incremental state has stored it. Builds after an edit are not stored.

- `cargo build`, `cargo run` and `cargo test` in the root cover all packages (`default-members`), but only a build updates `target/debug/app`. After `cargo test`, `make test` or `cargo build -p app` that program is missing or old, because it belongs to `actaz-server`: run `make dev-build` before you start or migrate the app. CI builds it before the tests with `cargo build --bins --tests`, and on `main` once more without the test dependencies, so a link error still shows up. `--tests` keeps the dependency features of the tests: a plain `cargo build` turns off a few of them (`cms`, `num-bigint`, `displaydoc`) and compiles both large crates again. A build without the test dependencies runs in `release.yml` and in `make dev-build`, not in the CI of a pull request.
- `target/debug/actaz` is a small program for the `laravel` command, which starts only a program of the root package. It hands over to `target/debug/app`.

## The program that CI built

For every push to a pull request and to `main`, CI keeps the server program and the built screens for five days (artifacts `server-program` and `screens` of the workflow `CI`). They are there a few minutes after the push, also when a test fails later. So a check in a browser needs no build of its own:

```sh
run=$(gh run list -w CI -c "$(git rev-parse HEAD)" -L 1 --json databaseId -q '.[0].databaseId')
gh run download "$run" -n server-program -D target/ci && tar --zstd -xf target/ci/server-program.tar.zst -C target/ci
gh run download "$run" -n screens -D target/ci/screens && rm -rf public/build && mv target/ci/screens public/build
DATABASE_URL=... target/ci/app migrate
```

- In a pull request CI builds the merge with `main`, so the program can be newer than the checkout.
- It has the dependency features of the tests, no debug information, and is made by Cranelift: never put it on a server.
- It runs on Ubuntu 24.04 or newer. Use only runs of branches of this repository, not of a fork.

## One integration-test binary

All files in `tests/` are modules of one test target, `integration` (`tests/main.rs`, `autotests = false` in `Cargo.toml`). Before, each of the 92 files was its own binary that linked the whole application (350 to 490 MB each, about 35 GB per build).

- `main.rs` has no test harness (`test = false`) and the libraries have no doctests (`doctest = false`): each cost a full pass per edit.
- `scripts/check-test-modules.py` (in `make check` and CI) fails when a `tests/*.rs` file is missing from `tests/main.rs`, since such a file would never compile or run.
- Run one file: `cargo +nightly-2026-11-13 --config .cargo/cranelift.toml test --test integration agenda::`
- Run one test: add its name after the module, e.g. `agenda::the_board_requires_agenda_view`.
- A new test file needs a `mod <file>;` line in `tests/main.rs` and in one file of `tests/areas/`. To split a long test file, turn `tests/<name>.rs` into `tests/<name>/mod.rs` plus submodules (still one binary, same `mod <name>;` line). Shared helpers live in `tests/common/` and are declared once there; use them with `use crate::common::<helper>;`.

## Area test programs

`tests/areas/` holds six smaller programs with the same modules as `tests/main.rs`: `filing` (certificates, court filing, NFS-e), `finance`, `agents`, `law`, `crm` and `platform`. They are for local work on one area:

`cargo +nightly-2026-11-13 --config .cargo/cranelift.toml test --test filing nfse_issuance::`

- They have `test = false` in `Cargo.toml`, so `cargo test`, `make test` and CI do not build them. The one `integration` binary stays the reference.
- `scripts/check-test-modules.py` fails when a module is in none of the area files or in two.
- Checking the NFS-e tests alone takes 1.5 s instead of 72 s for all tests. The crate you edit, and `app`, are still rebuilt after every edit.

## Checking threads and the disk

`.cargo/cranelift.toml` gives both crates and their tests `-Zthreads=4`. rustc checks code on one thread by default, and that was the longest part of a build. Measured on 2026-12-23, on a machine busy with other work:

| App from scratch | Checking | Whole build | rustc memory |
|---|---|---|---|
| One thread | 61 s | 190 s | 9.0 GB |
| Four threads | 15 s | 99 s | 9.8 GB |

The threads take slots from Cargo's job count, so set `CARGO_BUILD_JOBS` to 4 or more, and build one large target at a time when memory is short.

With one crate, a build after a one-line edit took 103 s, of which the machine waited 62 s for the disk. It wrote about 3 GB: the incremental state (1.3 GB), the library (0.6 GB), the server binary (0.55 GB) and the test program (0.6 GB). On an encrypted disk, check that TRIM reaches the SSD: `lsblk -D` must show a `DISC-MAX` above 0 for the root volume.

## What an edit still costs

Measured on 2026-12-23: one line changed in a `law` page, then `cargo test --test law --no-run` with four jobs, second edit. It took 47 s, but only about 18 s of CPU. Compiling `app` was 9.5 s, checking the test program 2.5 s, and linking it 22 s. The same link takes 2 s to a memory disk and 9 to 79 s to the real one, so an edit mostly waits for its 1.5 GB to be written:

| Written | Before | With shorter names and fewer symbols |
|---|---|---|
| test program | 645 MB | 506 MB |
| `app` library and its metadata | 272 MB | 224 MB |
| rustc's incremental state (`app` and the test program) | 582 MB | 561 MB (not changed by this) |
| **whole edit, counted by the system** | **1,545 MB** | **1,293 MB** |

CPU time went from 17.6 s to 15.9 s, which is within the noise. With `--test filing` the edit writes 1,251 MB instead of 1,448 MB. Three settings in `.cargo/cranelift.toml` bring the smaller files. Sizes of the `law` test program with each:

| Function names | as linked before | `-no-pie` | `-no-pie` and `-X` |
|---|---|---|---|
| `v0` (rustc's default) | 643 MB | 595 MB | 553 MB |
| `legacy` (used) | 593 MB | 545 MB | **503 MB** |
| `hashed` | 559 MB | 511 MB | 469 MB |

`legacy` names leave out the generic arguments, so backtraces get shorter lines and still name every function. `hashed` names and the linker flag `-x` save more, but backtraces then show no function names.

**Crates by page area were measured and not built.** With `erp`, `adm` and the migrations deleted from `app`, a `law` edit saved 3.9 s of CPU and 265 MB: 24% and 20% of the edit above with the smaller files (15.9 s and 1,293 MB). The code was only deleted for the test, no crate was built; a real split saves less, because `app` still depends on every area and is built again. The limit for going on was 25% of both. `law` is the largest area: an edit in `erp` or `adm` could gain more, which was not measured.

**Memory.** `cargo test --no-run` with four jobs, no incremental state and dependencies from kache used at least 10.5 GB of rustc memory at its peak (summed over the processes, so shared pages count twice; the first seconds of that compile were not sampled). That is `actaz-core` (5.7 GB) next to its own unit tests (4.8 GB). `app` next to its unit tests needs 8.7 GB, the `integration` program 6.9 GB.

## Seeded test databases

`src/testing.rs` calls `seed_once(crate::seeders::database)`: each test database copy is seeded once when it is built (after each recompile), and every test starts with the demo firm, users, profiles, permissions and court calendar in place. Before, most tests ran that seeder themselves, about 270 ms each, which was 80% of the integration run.

- Don't call `app.seed(seeders::database)` in a test: it is skipped anyway.
- A test that needs a table without the seeded rows deletes them at its start (see `tests/tjsp_calendar_import.rs`); the deletion rolls back with the test.
- Reuse seeded rows (firm `gammaro-goncalves`, the TJSP/TRF3/TRT2/STF/STJ courts) instead of creating duplicates.
- A test that only needs the database scope takes `_: Application`.

## Measured on this machine (16 cores, 31 GB RAM, 2026-12-17)

| | Before: 92 test binaries | After: one test binary |
|---|---|---|
| Cold `cargo test --no-run` | 20 min 43 s | 4 min 12 s, 7.3 GB peak RAM |
| Rebuild after a one-line change in `src/` | not measured | 68 s to 111 s (machine under other load), about 4 GB peak RAM |
| Build directory size | 172 GB (accumulated across worktrees and toolchains) | 6.6 GB |
| Full test run (1276 tests) | about 21 min including the build | 2 to 4 min |
| Integration tests only, 2 threads | 209 s with per-test seeding | 91 s with `seed_once` |
| `clippy --all-targets` (warm) | not measured | 32 s |
| Second worktree, cold | waits on the first worktree's lock | 157 s, 98.8% of crates from kache |

## Optimized dependencies

`.cargo/cranelift.toml` builds every dependency at `opt-level = 3` and only the crates of this repository at 0. An edit still rebuilds only those, but code that runs in dependencies (crypto on portable backends, multipart parsing, PDF) is fast: a 10 MiB receipt upload test went from 64 s to 15 s and the maximum-size Vault document test from 12.5 s to 8 s. The cost is one cold dependency build of about 6 minutes, which kache then shares with every worktree.

## Cranelift limits that matter here

- **Panics abort.** The rustup Cranelift component ships without unwinding support (rustc_codegen_cranelift#1567), so `catch_unwind` does not catch. Code that depends on a caught panic behaves differently in dev than in a release. Tests must not depend on it either: the test-only `NoNetworkGeminiTransport` returns a network error instead of panicking for this reason. A handler panic kills the dev server instead of returning a 500.
- **Some SIMD intrinsics are missing** (rustc_codegen_cranelift#171), and the gap depends on the CPU: code that picks AVX-512/VAES at run time passes on a machine without them and aborts on one with them (a GitHub runner aborted in `aes`). `.cargo/cranelift.toml` selects portable code for `zmij` (`--cfg miri`), `aes`, `polyval` and `chacha20` (`*_backend="soft"`). If a new crate aborts with `... is not yet supported`, add its portable switch there.
- A test that fails only under Cranelift is a tooling problem until shown otherwise. `release.yml` runs the whole suite on LLVM before each milestone release.

## Bumping the nightly

Change `nightly-2026-11-13` in `Makefile`, `.github/workflows/ci.yml` and this file together, and run `make check`.
