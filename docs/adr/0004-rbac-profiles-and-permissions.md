# ADR 0004: Two-Tier RBAC (Profiles and Granular Permissions)

- **Status:** Accepted
- **Date:** 2026-12-02

## Context

Brazilian law firms have distinct operational roles: firm administrators, autonomous partners/lawyers, supervised associates/interns, and administrative collaborators. Access must also be auditable and revocable immediately (Art. 46 LGPD, Art. 34 EOAB).

## Decision

We implement a two-tier RBAC model stored in PostgreSQL:
- `profiles`: firm-level or system-seeded role templates (`Administrator`, `AutonomousLawyer`, `SupervisedLawyer`, `Collaborator`).
- `permissions`: catalog of granular module/action keys (e.g., `crm.contacts.view`, `law.cases.manage`, `adm.users.manage`).
- `profile_permission`: many-to-many mapping of profiles to permissions.
- `firm_user`: joins `users` to `firms` with a `profile_id` and `active` flag.

Authorization is enforced via `#[policy]` structs in `src/models/` and `ValidatesRequest::authorize` on every `#[laravel::input]` struct.

## Consequences

- One framework session guard (`User`) handles authentication; authorization is firm-scoped and policy-driven.
- Instant revocation is achieved by updating `firm_user.active` or `firm_user.profile_id` and logging the change in `activity_log`.
