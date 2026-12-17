# PLATFORM Migration Gaps and Stand-ins

Stand-ins and deferred capabilities of the PLATFORM port (issue #289), so each later slice closes its boundary before cutover.

## Slice 1 — Config, helpers and boot checks

| Area | Stand-in / Current State | Owner |
| --- | --- | --- |
| Database role boot check | `services/dbrolecheck` ports `assess`, `serves_http`, `enforced` and `run` (tested). laravel-go v0.3.0 has no `booted` hook in `laravel.Options`, so nothing calls `Run` at boot and a superuser role is not refused at start-up yet. | PLATFORM (needs a framework hook or a `main.go` pre-flight) |
| Durable disk boot warning | `bootstrap.EphemeralDurableDisks` is evaluated while the disks are configured and logs the Rust warning in production. The WhatsApp fake-provider warning belongs to the AGENTS/CRM channel wave. | PLATFORM |
| `/api/version` | Returns the framework version (`laravel.Version`, `v0.3.0`), not the Rust crate version. | none |
| Column encryption without AAD | The Go column cipher (`go.laravel.com/crypt`) keeps the Rust property: a column ciphertext is not bound to a firm or column, while Vault envelopes are (`support/sealed` tests). | none |

## Slice 2 — Members, invitations, SoD and access review

| Area | Stand-in / Current State | Owner |
| --- | --- | --- |
| Invite accept with two-factor | `POST /convites/{token}` for an existing account with 2FA enabled refuses (`msgTwoFactor`) instead of redirecting to `/login/2fa`. The Rust row `existing_account_invite_accept_goes_through_the_two_factor_challenge` stays unmapped until the 2FA slice. | PLATFORM (2FA slice) |
| OAB registrations order of checks | `Store` authorises and loads the member before validating the input (Rust validated first); an unknown member is a 404 before a 422. Stricter, not looser. | none |
| SoD delete route | Go ServeMux rejects `DELETE /adm/users/sod-overrides/{rule_key}` next to `DELETE /adm/users/{member_id}/convite`; one dispatcher route (`members.DeleteUsersChild`) serves both. | none |
| `fake_services_and_money_formatting_work` | Exercises the Rust `FakeLlmProvider` and `FakeWhatsappClient`, which belong to the AGENTS and CRM channels; left unmapped. | AGENTS / CRM |
| `crm_lists_only_matching_contacts_from_the_active_firm` | CRM list filtering and triage ciphertext; owned by the CRM module; left unmapped. | CRM |
| `erasure_decision_and_client_funds_no_auth_sod` | Needs the erasure slice and client funds; left unmapped until then. | PLATFORM (erasure slice) |
| `auth.login` event | The sign-in handler now dispatches `events.UserLoggedIn` (it was never dispatched before), so the `auth.login` activity entry exists as in Rust. | none |
