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
layer. It runs in `make check` and in CI, and it has no list of exceptions.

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
pinned to the name they already had, and a test in `src/jobs/mod.rs` holds these names.

### 4. The planned crates

One step and one pull request each, and only while each makes builds clearly faster:

1. base: `support`, `config`, `models`, `events`, `mail`
2. certificates
3. core services: the services that use each other in a circle, as one crate
4. `nfse` with `invoicing`; `court_filing`
5. services that touch everything: retention, LGPD requests, member removal, reports
6. `http`
7. `app`: the rest, with a `pub use` for every old path

laravel-rust finds listeners, commands, scheduled tasks, config sections and seeders by crate, and only `app` is searched
without being asked. A listener in another crate is **silently ignored** until that crate is registered, and sealing a case
would then leave its other copies readable. So `listeners` stays in `app`.

## Consequences

- New shared code goes to the lowest layer that has what it needs. The guard says so early, not when a crate is split.
- What follows a sealed case is now read in `services::case_sealing`, not in the model. Whoever adds a new copy of a
  case's text adds it there.
- An event hides who does the work. It is used only where a function cannot move.
