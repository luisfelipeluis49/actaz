# ADR 0090: First Production Start: Demo Data, First Firm, Trusted Proxies

- **Status:** Accepted
- **Date:** 2026-12-24
- **Issues:** [#486](https://github.com/luisfelipeluis49/actaz/issues/486), [#450](https://github.com/luisfelipeluis49/actaz/issues/450)
- **Related:** [ADR 0003](0003-multi-tenancy.md) (tenant isolation), [ADR 0062](0062-user-lifecycle-revocation-sod.md) (invitations), [ADR 0076](0076-database-role-least-privilege.md) (start checks), [deploy guide](../deploy.md)

## Context

Before the first online server, five things were missing:

- `db:seed --force` belongs to every deploy, and it created a demo firm with four accounts whose password is public.
- Without the demo firm there was no way to create a firm. An invitation needs a member who sends it.
- Behind a proxy, every visitor had the address of the proxy: one login lock for everybody, and useless audit records.
- laravel-rust answers in production only for the host of `APP_URL` and its subdomains. A firm with its own domain got 400.
- The production warnings of `src/app.rs` ran before the logger was installed, so nobody saw them (#450).

## Decision

### 1. The seeder has two parts

`database/seeders/reference.rs` runs in every environment: permissions, access profiles, courts and calendars, and new
default categories for the firms that exist. `database/seeders/demo.rs` runs only when `APP_ENV` is `local` or
`testing`. Any other value, also an unknown one, gets no demo data.

### 2. A demo account stops the production web server

Databases seeded before this change can still hold the accounts. At the start, the web server counts the demo accounts
that have an active membership and still have the demo password, and refuses to start when there is one. The list of
accounts is in `src/services/demo_account_check.rs`, and the demo seeder creates its accounts from the same list. Only
rows with a demo e-mail are hashed. As in ADR 0076, commands skip the check, and a query that fails only logs a warning.

### 3. `firm:create`

The command creates the firm, its defaults and the invitation of the first administrator in one transaction. The
defaults come from `src/services/firm_setup`, which the seeders use too. It is the normal invitation of ADR 0062, so the
rules for an e-mail that already has an account are the same, and no password is typed, shown or stored. In the activity
log, both entries have no user and `"source": "console"`.

The e-mail leaves inside the transaction. Nobody could repeat the invitation in a firm without members, so an e-mail
that fails undoes the firm. With `--print-invite-link` the command prints the link and sends no e-mail. In production
the `log` mailer is refused, because it would write the secret link to the log and deliver nothing.

### 4. Proxies and hosts

`TRUSTED_PROXIES` lists the addresses and networks whose `X-Forwarded-*` headers count. Empty means nobody. The app
always passes the list to laravel-rust, which otherwise trusts any sender on Laravel Cloud. A wrong entry stops the
program; `*` and a network of size 0 stop the production web server.

`refuse_unknown_hosts` replaces the host check of laravel-rust. Outside `local` and `testing` it answers for the host of
`APP_URL` and its subdomains, the marketing site, and the domain of every firm, and gives 400 to any other host.
laravel-rust prefers `X-Forwarded-Host` to `Host`, and many proxies hand on what the visitor wrote there. So a request
whose `X-Forwarded-Host` differs from its `Host` gets 400 in every environment. The proxy must keep `Host`.

### 5. Files on a local disk need consent

The production web server refuses to start while the Vault, site assets, filing proofs or case expense receipts are on a
local disk. `DURABLE_FILES_ON_LOCAL_DISK=accepted` allows it for a server whose disk survives a deploy, and every
production process then logs a warning. The fake WhatsApp provider only logs a warning: it loses no data.

These checks run in the `booted` hook, after the logger is installed.

## Consequences

- An environment that is not `local` or `testing`, such as staging, starts empty. Use `firm:create` there too.
- **A deployment that ran without these settings must set them first:** `TRUSTED_PROXIES` when a proxy is in front, and
  S3 storage or `DURABLE_FILES_ON_LOCAL_DISK`.
- A proxy whose addresses are not known cannot be listed. Its `X-Forwarded-*` headers are then ignored.
- An invitation of `firm:create` that expires cannot be repeated from the console yet.
- `www.` before the domain of a firm is not served. Redirect it in the proxy.
- Secure cookies depend on an `https` `APP_URL`, not on the headers of the proxy.
