# ADR 0089: Layers of `src/`, and the Crates They Become

- **Status:** Accepted
- **Date:** 2026-12-23
- **Related:** [ADR 0077](0077-cranelift-dev-builds-and-go-revert.md) (dev builds), [ADR 0014](0014-sealed-cases-encryption-and-visibility.md) (sealing), [dev builds](../dev-builds.md)

## Context

`app` is one crate, so every edit rebuilds all of it. Several crates would rebuild only the part that changed, but Cargo
does not allow circles between crates, and the code had many: services called HTTP handlers, models called services and
queued jobs. Before any file moves to a crate, the links have to point one way.

## Decision

### 1. The layers

From the lowest to the highest. Code uses its own layer and the layers below it, never one above.

| Layer | Holds |
| --- | --- |
| `support`, `config` | Helpers without the app's records; typed settings |
| `models` | Records, their states, rules, policies and factories |
| `events`, `mail` | What services announce and send. They hold models at most |
| `services` | What the app does, with its permission checks when more than one caller needs them |
| `jobs`, `listeners` | Entry points of the queue and of events. They call services |
| `http` | Handlers and middleware: read the request, call, answer |
| `routes`, `console`, `seeders`, `app.rs`, `testing.rs`, `lib.rs`, `main.rs` | Wiring. May use everything |

`scripts/check-layers.py` fails on a link that points up, with file and line, and on a new entry in `src/` without a
layer. It also fails when the modules of `crates/core/src/lib.rs` are not exactly the layers up to `services`, and on a
`#[job]` without a `name`, and on other Rust files in `crates/`, which guards that read `src/` would miss. It runs in
`make check` and in CI, and it has no list of exceptions.

### 2. When a lower layer needs something from a higher one

1. **Move the function down**, or the caller up. This is almost always enough. A check that two callers share moves with
   the function, so both still run it. The old path may stay as a `pub use`.
2. **Dispatch an event** when a record has to set off work above it. Its listener is `#[listener(at_dispatch)]`: it runs
   at once, inside the caller's transaction, and its error is the caller's error. Models define their own events.
   - `CaseSealingChanged`: `services::case_sealing` seals or removes everything else that holds the case's text. One
     listener runs all steps in a fixed order, so a case is never sealed halfway.
   - `UnsealedCaseSaved`, `CalendarProposalMade`, `DocumentValidationRequested`.

A job that a service dispatches lives with that service, and `jobs` lists it again with `pub use`.

### 3. Names in the database do not follow the code

laravel-rust names a job, queued listener, workflow, callback and notification after its module path unless
`name = "..."` is given, and stores that name in the queue. **Every one of them gets a name.** The jobs that had none are
pinned to the name they already had, and a test in `src/jobs/mod.rs` holds these names. `check-layers.py` checks only
`#[job]`: the app has no queued listener, workflow, callback or notification yet. Whoever adds the first one extends it.

### 4. The first cut: below `http`

The first plan began with a base crate of `support`, `config` and `models`. That is 0.6 of 6.9 MB of code, so nearly
every edit would still have rebuilt the rest. The cut is at the largest line that is already clean:

| Package | Holds |
| --- | --- |
| `actaz-core` (`crates/core`) | `support`, `config`, `models`, `events`, `mail`, `services` |
| `app` (root) | `jobs`, `listeners`, `http`, `routes`, `console`, `seeders`, `testing`, `app.rs`, migrations, all tests in `tests/` |
| `actaz-server` (`crates/server`) | `src/main.rs`. The program is still `target/debug/app` and `target/release/app` |

- **No file moved.** `crates/core/src/lib.rs` names the folders of `src/` with `#[path]`. Guards that read
  `src/services/...` and the history stay as they are.
- **No path changed.** `app` lists the modules again, so `crate::services::…` and `app::services::…` work as before.
- **The server has its own package** because Cargo builds the programs of a package for each of its integration tests.
- **The root package keeps one small program**, `actaz` (`crates/cli`). The `laravel` command starts only a program that
  belongs to the root `Cargo.toml`; this one hands over to `app` in the same folder.

Measured results are in [dev builds](../dev-builds.md#two-crates). A further cut needs the same proof: measure a prototype
first, and stop when builds do not get clearly faster. The most it can bring is known: an edit in a group of services with
a crate of its own above the core still costs at least a handler edit, which is 26 to 40 seconds less than a service edit
today. A crate below the core brings nothing for edits in it, because everything above is still built again.

Crates by page area (`law`, `erp`, `adm`, migrations) were measured on 2026-12-23, by deleting code from `app`, and not
built: at best they save 24% of the CPU time and 20% of the bytes written of an edit in `law`, the largest area, and the
limit was 25% of both. The numbers are in [dev builds](../dev-builds.md#what-an-edit-still-costs).

### 5. Registration is explicit and tested

laravel-rust finds listeners, commands, scheduled tasks, config sections, services, seeders and auth pages by crate, and
searches only `app` without being asked. Anything in another crate is **silently ignored** until that crate is registered; a listener
that seals the copies of a case would then never run. `actaz_core::CoreServiceProvider`, added in `src/app.rs`, registers
the core crate. `tests/registration.rs` compares the attributes in the source with what the compiled crates offer and with
what the application holds, for both crates.

Listeners, commands, seeders and auth pages stay in `app`: they are entry points. The provider does not register the last
two, and a test fails when one of them appears in a core folder.

## Consequences

- New shared code goes to the lowest layer that has what it needs. The guard says so early, not when a crate is split.
- What follows a sealed case is now read in `services::case_sealing`, not in the model. Whoever adds a new copy of a
  case's text adds it there.
- An event hides who does the work. It is used only where a function cannot move.
- `pub(crate)` in the core layers now ends at `services`. What a job or handler needs is `pub`, and its comment says which
  check the caller has to make.
- Log lines and error types of the core layers begin with `actaz_core::` instead of `app::`.
