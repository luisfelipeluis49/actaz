# ADR 0028 — CRM intake checklists

**Status** Accepted for M2 ([#41](https://github.com/luisfelipeluis49/actaz/issues/41), 2026-12-04)

A firm administrator manages reusable checklist templates. Each template has a name, an optional opportunity practice area, and an ordered list of required or optional document and task items. The practice area describes the template and is displayed in the picker. A member may apply any of their firm's templates to an opportunity. The database seeder adds generic document collection and written engagement templates to each existing firm. Reseeding preserves administrator edits.

Every application creates a separate checklist with the template's name and an ordered snapshot of its items. A template edit affects subsequent applications. Each item starts pending and records the firm member and timestamp of its current status. Team members may correct an item back to pending or change it to received or waived. Waiving requires a trimmed reason of at most 160 characters. The UI asks the member to omit personal data. Reasons are stored with the item, excluded from validation old input, and omitted from audit metadata.

Rule 6 permits administrative document collection. The same `crm.contacts.manage` permission used for contact administration allows members, including Collaborators, to apply templates and record statuses. Template management requires the Administrator profile. Contact viewers can read their firm's checklists. At write entry points, resource IDs are resolved within the active firm before validating input. Composite foreign keys enforce tenant consistency.

Template changes, checklist application, and status changes are committed with their activity log entries. Entries use record IDs and status values. The Kanban query includes the count of required pending items without additional per-card database calls. After a successful move to won, the board receives a one-time Inertia warning listing required pending items and their checklists. Items already received or waived are excluded, and the existing conversion transaction remains authoritative.

The written engagement template can record receipt of a signed contract and completion of the firm's legal team's review. A checklist records intake status only and does not perform a legal review or sign-off. Contract generation, file upload and storage, and electronic signature follow the Vault ([#59](https://github.com/luisfelipeluis49/actaz/issues/59), M4).
