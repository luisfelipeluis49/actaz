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
rows with a demo e-mail are hashed. Commands skip the check. A database that does not answer is handled as in ADR 0076.

### 3. `firm:create` and `firm:invite`

The command creates the firm, its defaults and the invitation of the first administrator in one transaction. The
defaults come from `src/services/firm_setup`, which the seeders use too. It is the normal invitation of ADR 0062, so the
rules for an e-mail that already has an account are the same, and no password is typed, shown or stored. In the activity
log, both entries have no user and `"source": "console"`.

The e-mail leaves inside the transaction. Nobody could repeat the invitation in a firm without members, so an e-mail
that fails undoes the firm. With `--print-invite-link` the command prints the link and sends no e-mail. In production
the `log` mailer is refused, because it would write the secret link to the log and deliver nothing. The invitations that
members send are refused for the same reason.

`firm:invite` repeats the first invitation, to the same or to a corrected address, only while the invited administrator
is the only member and has not accepted. Without a new address or name it renews the link; otherwise it withdraws the
invitation, with the account that was made for it, and issues a new one. Both are typed again then, because the wrong
address can belong to somebody of another firm. Later invitations belong to the firm.

### 4. Proxies and hosts

`TRUSTED_PROXIES` lists the addresses and networks whose `X-Forwarded-*` headers count. Empty means nobody. The app
always passes the list to laravel-rust, which otherwise decides by the hosting platform. A wrong entry stops the program.
`*`, IPv4 networks larger than `/8` and IPv6 networks larger than `/16` stop the production web server: two halves of the
internet are as wrong as the whole. `10.0.0.0/8`, the largest private network, passes. An empty list only logs a
warning, because a server without a proxy is right to have one.

`refuse_unknown_hosts` replaces the host check of laravel-rust. Outside `local` and `testing` it answers for the host of
`APP_URL` and its subdomains, the marketing site, and the domain of every firm, and gives 400 to any other host.
laravel-rust prefers `X-Forwarded-Host` to `Host`, and many proxies hand on what the visitor wrote there. So a request
whose `X-Forwarded-Host` differs from its `Host` gets 400 in every environment. The proxy must keep `Host`.

The domains of the firms are kept in memory for 60 seconds. An unknown host makes ActaZ read them again, at most once per
second, so made-up hosts cannot flood the database. While the database does not answer, no host is refused: pages of a
firm do not work then, but static files must.

Links that leave ActaZ (invitations, the client portal, the webhook address of the payment provider) use the domain of
the firm and the scheme and port of `APP_URL`, never the address of the request. In production they are always `https`.
The return address for Microsoft 365 keeps the host of the request, because the session cookie is there, with the same
rule for scheme and port. Only with `APP_ENV=local` does the address of the request count. So a copy of the production
database on another server links to production until its `firms.domain` is changed.

### 5. Files on a local disk need consent

The production web server refuses to start while the Vault, site assets, filing proofs or case expense receipts are on a
local disk. `DURABLE_FILES_ON_LOCAL_DISK=accepted` allows it for a server whose disk survives a deploy, and every
production process then logs a warning. The fake WhatsApp provider only logs a warning: it loses no data.

### 6. What counts as production

`counts_as_production` in `src/config/deployment.rs` is true for every `APP_ENV` except `local`, `testing` and `staging`.
All start checks use it, also those of the database role and the session driver. A misspelled `prod` keeps the
protection, and a warning names it. Demo data has a stricter list: `staging` gets none.

Warnings also name a `MAIL_MAILER` that writes to the log and an `APP_URL` without `https`. The checks run in the
`booted` hook, after the logger is installed.

## Consequences

- An environment that is not `local` or `testing`, such as staging, starts empty. Use `firm:create` there too.
- **A deployment that ran without these settings must set them first:** `TRUSTED_PROXIES` when a proxy is in front, and
  S3 storage or `DURABLE_FILES_ON_LOCAL_DISK`.
- A proxy whose addresses are not known cannot be listed. Its `X-Forwarded-*` headers are then ignored.
- The web server needs its database within 30 seconds of its start. The service manager should start it again after that.
- `www.` before the domain of a firm is not served. Redirect it in the proxy.
- Secure cookies depend on an `https` `APP_URL`, not on the headers of the proxy.
