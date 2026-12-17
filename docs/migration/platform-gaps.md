# PLATFORM Migration Gaps and Stand-ins

Stand-ins and deferred capabilities of the PLATFORM port (issue #289), so each later slice closes its boundary before cutover.

## Slice 1 — Config, helpers and boot checks

| Area | Stand-in / Current State | Owner |
| --- | --- | --- |
| Database role boot check | `services/dbrolecheck` ports `assess`, `serves_http`, `enforced` and `run` (tested). laravel-go v0.3.0 has no `booted` hook in `laravel.Options`, so nothing calls `Run` at boot and a superuser role is not refused at start-up yet. | PLATFORM (needs a framework hook or a `main.go` pre-flight) |
| Durable disk boot warning | `bootstrap.EphemeralDurableDisks` is evaluated while the disks are configured and logs the Rust warning in production. The WhatsApp fake-provider warning belongs to the AGENTS/CRM channel wave. | PLATFORM |
| `/api/version` | Returns the framework version (`laravel.Version`, `v0.3.0`), not the Rust crate version. | none |
| Column encryption without AAD | The Go column cipher (`go.laravel.com/crypt`) keeps the Rust property: a column ciphertext is not bound to a firm or column, while Vault envelopes are (`support/sealed` tests). | none |
