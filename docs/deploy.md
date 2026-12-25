# Deploying ActaZ on Laravel Cloud

ActaZ compiles to a single Rust binary (`app`) with an optional Node.js Inertia SSR sidecar. Laravel Cloud auto-detects the `laravel-rust` dependency in `Cargo.toml`.

## Build & Runtime Commands

- **Build command:** `npm ci && npm run build && npm run build:ssr && cargo build --release`
- **Web server:** `./target/release/app`
- **Health check route:** `GET /up` (registered in `src/app.rs`)
- **Deploy migration command:** `./target/release/app migrate --force`
- **Backfill contact match keys (once on the #174 deploy, before traffic):** `./target/release/app contacts:backfill-match-keys`. It is idempotent and batched per firm; run it right after `migrate --force` and before opening traffic because capture, WhatsApp, and client-portal lookups read only from `contact_match_keys` (no fallback scan).
- **Recompute WhatsApp phone hashes (once on the #228 deploy, before traffic):** `./target/release/app whatsapp:recompute-phone-hashes`. It is idempotent and batched; it recomputes keyed `phone_hash` blind indexes on non-erased `whatsapp_threads` and non-null `whatsapp_webhook_events` from their encrypted phone/payload columns (`whatsapp_hourly_turn_caps` is ephemeral and expires within 24h).
- **Seed after migrating:** `./target/release/app db:seed --force`. It's idempotent, and it grants new permissions to the access profiles and gives existing firms new default categories. Without it, users get 403 on modules that add permissions. It creates no firm and no user, except with `APP_ENV=local` or `testing`. See README, "Seeding after migrations".
- **Queue worker command:** `./target/release/app queue:work`
- **Scheduler command:** `./target/release/app schedule:work`

## First start of a new server (#486)

The decisions behind this section are in [ADR 0090](adr/0090-first-production-start.md).

1. Set the environment: the [checklist](#production-environment-checklist), the [proxy](#proxy-and-hosts), [object storage](#object-storage), and the [e-mail delivery](#e-mail-delivery).
2. Point the firm's domain at the server, with a certificate. The invitation link is `https://<firm domain>/convites/...`.
3. Prepare the empty database and create the first firm:

   ```sh
   ./target/release/app migrate --force
   ./target/release/app db:seed --force
   ./target/release/app firm:create \
     --name "Silva & Souza Advogados" --slug silva-souza --domain silvasouza.com.br \
     --admin-name "Marina Souza" --admin-email marina@silvasouza.com.br
   ```

4. Start the web server, a queue worker and the scheduler. `GET /up` answers 200.
5. The administrator opens the link in the e-mail within 7 days, chooses a password and is signed in. Then the firm fills in and turns on [its public website](#the-public-website-of-a-firm-495).

**`firm:create`** creates the firm, its default categories, checklists and rules, and the invitation in one transaction. When a value is wrong, the slug or domain is taken, or the e-mail cannot be sent, it says so and creates nothing. It needs only the normal database role. If the e-mail already has an ActaZ account, the person accepts with the password of that account.

The public website of the new firm is off. Its administrator turns it on.

`--print-invite-link` prints the link and sends no e-mail, for a server that cannot send e-mail yet. **The link is secret:** whoever opens it first becomes administrator. Do not use the option where the output is recorded, such as a deploy log. With `MAIL_MAILER=log` (the default) in production, the command works only with this option.

**`firm:invite`** invites the first administrator again, when the invitation expired or had a wrong address or name:

```sh
./target/release/app firm:invite --slug silva-souza
./target/release/app firm:invite --slug silva-souza \
  --admin-name "Marina Souza" --admin-email marina.souza@silvasouza.com.br
```

To correct only the name, give it with the same address. The old link stops working at once. The command follows the rules of `firm:create` for e-mail and `--print-invite-link`, and is refused as soon as somebody has accepted an invitation of the firm. From then on, its administrators invite people under Administração → Usuários & Perfis.

## The public website of a firm (#495)

A firm's website shows only what the firm has published ([ADR 0091](adr/0091-own-public-website.md)). While it is off, the domain shows the login page, the client portal and the privacy notice; every other public page answers 404, and `robots.txt` disallows everything.

An administrator of the firm opens **Identificação pública do site** (`/adm/site-identity`) and

1. saves the responsible lawyer or firm, the OAB registrations and a privacy contact. Without them the website cannot be turned on and accepts no messages;
2. saves the content (the phone and address of the firm's record are filled in the first time, but not public before that): phone, e-mail, address, office hours, practice areas, and the lawyers who agreed to be shown. An empty field does not appear on the website. A published address also shows a Google map on the contact page;
3. chooses the colours and fonts and uploads a logo and an icon. Without them, the website shows the firm's initials;
4. turns on **Site público** and checks every page. While it is on, the data of step 1 can be changed but not removed.

Firms that existed before this version keep their website on, but it shows only their name, public identity, logo and colours until they save the content. The demo firm gets its content back from `db:seed`: run it once after `migrate` on an existing demo database.

## Demo accounts

`db:seed` creates the demo firm and its accounts only with `APP_ENV=local` or `testing`. Versions before #486 created them everywhere, with a public password. In production, the web server refuses to start while one of them can sign in with that password.

**Before the update, while the old version still runs,** look for these accounts under Administração → Usuários & Perfis:

- When a real person uses one, that person changes its password. The check looks for the demo password only.
- When a firm has no other administrator, invite one with a real address and wait until the invitation is accepted. The SQL below closes the demo accounts, and no command makes another administrator in a firm that already has members.

Then close the accounts that are left, before or after the update:

```sql
UPDATE firm_user SET active = false, status = 'suspenso', suspended_at = now()
WHERE user_id IN (SELECT id FROM users WHERE lower(email) IN (
  'admin@gammarogoncalves.com.br', 'autonomo@gammarogoncalves.com.br',
  'supervisionado@gammarogoncalves.com.br', 'colaborador@gammarogoncalves.com.br'));
```

This keeps the firm and its records, but it also closes an account whose password was changed: take such an address out of the list first. If you updated too early, start the old version again to do the first two steps.

## A locked-out administrator (#519)

A member who lost the phone and the recovery codes asks another administrator, who resets the second factor under
"Usuários & Perfis". For a firm with only one administrator, and for a person who belongs to several firms, run this on the server:

```bash
app user:reset-2fa --email maria@example.com --reason "Lost phone. Confirmed by a call to the number in the contract."
```

1. **First check who is asking.** Call a number that you already know from the contract. An e-mail alone is not enough: whoever reads the mailbox could
   also ask for a new password, and the second factor would be the only thing that still keeps them out.
2. Write in the reason how you checked. It stays in the activity log of the firm, so put no document number in it.
3. The command deletes the key and the recovery codes, ends every session and sends an e-mail to the person. The password does not change.
4. Ask the person to turn the two-step login on again at once, and to keep the recovery codes away from the phone.

## E-mail delivery

- **`MAIL_MAILER`**: the default, `log`, delivers nothing and writes the e-mails, with their secret links, to the log. In production ActaZ then logs a warning and refuses invitations of members and logins to the client portal. Set a real mailer and its secrets.
- **`MAIL_FROM_ADDRESS`** and **`MAIL_FROM_NAME`**: the sender. The default address is `hello@example.com`, which mail services refuse. Use an address of a domain that your mail service has verified.
- Links in e-mails and the webhook address for the payment provider use the domain of the firm, or `APP_URL` for a firm without a domain. In production they are always `https`, with the port of an `https` `APP_URL`. **A test server with a copy of the production database** would therefore send people to the production server: change `firms.domain` in the copy before the first start, and use the log mailer there.

## Proxy and hosts

- **`TRUSTED_PROXIES`**: the IP addresses and networks (CIDR) of the proxies in front of ActaZ, separated by commas. For a proxy on the same machine: `127.0.0.1,::1`. Default: empty, nobody is trusted, and a production web server logs a warning. List every proxy of the chain. Without it, all visitors have the address of the proxy: one person's wrong passwords lock the login for everybody, the audit records are useless, and ActaZ does not see `https`.
- **Refused values:** an entry that is no address stops the program, and so does an IPv4 address in IPv6 form (`::ffff:10.0.0.1`; write `10.0.0.1`). In production, `*`, IPv4 networks larger than `/8` and IPv6 networks larger than `/16` stop the web server.
- **With Cloudflare in front:** add the address ranges that Cloudflare publishes to `TRUSTED_PROXIES`, next to the local proxy, and keep them up to date. The local proxy must hand on the `X-Forwarded-For` that it gets and append the address of its sender. If it replaces the header, every visitor has an address of Cloudflare.
- **The proxy must** keep the `Host` header, append the client's address to `X-Forwarded-For`, and set `X-Forwarded-Proto`. A request whose `X-Forwarded-Host` is not equal to `Host` gets 400.
- **Hosts:** ActaZ answers for the host of `APP_URL` and its subdomains, the marketing host, and the domain of every firm. Any other host gets 400, except for `/up`, so a monitor can ask `http://127.0.0.1:<port>/up`. The domains are kept in memory for a minute: a new firm works at once or a second later, and a domain that a firm gives up is served for up to a minute. `www.<firm domain>` is not served: redirect it in the proxy.
- **`APP_URL`** must be `https`. The session cookies are `Secure` because of it, not because of the proxy headers.

## Required setup for website intake (#115)

**After upgrading, each existing firm must complete ADM → Identificação pública do site before its contact form, booking form, and assistant reopen.** An Administrator must save the responsible lawyer's or society's name, at least one OAB registration with UF, and a public email or phone that receives requests to revoke consent. The public Privacy page lists the configured channels. The migration leaves this setting empty. Verify the published details and all three intake surfaces after saving. See [ADR 0026](adr/0026-public-site-identity-gate.md).

## PDF files (#440, #467)

Invoices and drafts are drawn by the `actaz-pdf` Cloudflare Worker (`deploy/cloudflare-pdf`, [ADR 0088](adr/0088-pdf-engine.md)), deployed as described in [its README](../deploy/cloudflare-pdf/README.md).

The Worker draws with [blood-pdf](https://github.com/luisfelipeluis49/blood-pdf). The Workers Free plan allows 10 ms of CPU per request. Documents of up to about ten pages stay under it. Longer ones go over it; all were answered in the tests on Cloudflare, but the plan does not promise that ([ADR 0088 section 9](adr/0088-pdf-engine.md)). When a new version of the app changes what it sends to the Worker, deploy the Worker first.

Set on the web server:

- `PDF_SERVICE_URL`: the Worker address, without a path. It must be `https`; `http` is accepted only for this machine.
- `PDF_SERVICE_TOKEN`: the same value stored in the renderer's token secret.

Without them the app runs, and asking for a PDF answers 503 and logs which setting is wrong.

## CRM consent migration

Schedule downtime for the release containing `2026_12_04_000500_create_contact_consents`. Stop the old web server,
workers, and scheduler before running the new binary's migration command. Seed after the migration completes, then
start the new web server, workers, and scheduler. Use a deployment with no rolling overlap. The migration renames
the privacy acknowledgment column and converts existing triage text to ciphertext in place.

## 2027 tax rules migrations (#473)

Schedule downtime for the release containing `2026_12_23_004950_add_tax_rules_from_2027` and
`2026_12_23_004960_estimate_taxes_from_2027`. These migrations drop columns read by the previous binary
(`invoices.csrf_cumulative_cents`, `firms.iss_retention_bps`, `firm_nfse_settings.iss_rate_bps`,
`firm_tax_profiles.iss_mode`, `firm_tax_profiles.iss_rate_bps`, `firm_tax_profiles.pis_bps`,
`firm_tax_profiles.cofins_bps`, and `firm_tax_profiles.withholding_defaults`), so old and new binaries must **not**
serve traffic simultaneously (no rolling overlap). Stop the old web server, queue workers, and scheduler before running
`./target/release/app migrate --force` and `./target/release/app db:seed --force`, then start the new binary.

## CRM follow-ups job

The release with `2026_12_04_000800_create_follow_ups` adds the hourly `follow_ups.sweep` job (`SweepFollowUps`, [ADR 0024](adr/0024-crm-follow-ups.md)). It needs the scheduler and a queue worker. No flag or secret is needed. The job is idempotent and only updates `follow_ups` rows. It sends nothing to leads. The migration doesn't backfill: only leads created after the deploy get follow-ups.

## Assistant panel API and stalled-run sweep (#393)

The release with `2026_12_21_004550_add_contact_and_run_control_to_agents` and `2026_12_21_004600_add_office_agents_and_actions` adds the every-minute `agent_runtime.sweep_stalled` job (`SweepStalledAgentRuns`, [ADR 0083](adr/0083-agent-panel-api-and-run-control.md)) to fail runs stuck in `running` past the job lifetime. It needs the scheduler and a queue worker. No new environment variables or flags are required; the panel API uses the existing Gemini and per-firm "IA no ERP" configuration.

## Database role

`DATABASE_URL` must use a role that is **not a superuser** and, ideally, has no `BYPASSRLS` or `CREATEROLE`. The role may own its tables: it is also the migration role. In production, when the app serves HTTP, it refuses to start for a superuser role and logs a warning for `BYPASSRLS` or `CREATEROLE`. `migrate` and `db:seed` skip the check. The web server waits up to 30 seconds for the database and then refuses to start, so the service manager should start it again. Keep `APP_ENV=production` in the deployment (local development uses `APP_ENV=local`). See [ADR 0076](adr/0076-database-role-least-privilege.md).

## Sessions (#472)

Set nothing: sessions live in the `sessions` table, with their content encrypted ([ADR 0062](adr/0062-user-lifecycle-revocation-sod.md), amendment of 2026-12-23). In production the web server refuses to start with `SESSION_DRIVER=cookie`, `file` or `memory`, because a logout does not end such a session safely. `migrate`, `db:seed` and the workers skip this check.

- **First deploy with this change:** the table already exists, so there is no migration. Sessions in old cookies stop working, so everybody signs in once. A browser with "remember me" is signed in again by itself, unless a firm of the person has a session limit (below).
- `SESSION_DRIVER=redis` starts, but turning 2FA on or off does not end the open sessions of other devices there. The same happens with another `SESSION_TABLE` or `SESSION_CONNECTION`. Leave all three unset.
- `SESSION_LIFETIME` (minutes without a request, 120 by default) also decides when a row counts as expired. The `retention.apply` job deletes expired rows daily, so it needs the scheduler and a queue worker.
- **Session limits (#476):** an idle limit or a maximum session age in `/adm/seguranca` also ends "remember me" for the members of the firm. They type the password after `SESSION_LIFETIME` without a request, even when the limit is longer. There is no migration. A login that waits for its 2FA code during the deploy starts again.
- Leave `SESSION_ENCRYPT` unset. `false` stores the session content as readable text.

## Required Laravel Cloud Resources

1. **Database:** Serverless PostgreSQL (`database-postgres` feature enabled in `Cargo.toml`). Future `pgvector` extension for RAG.
2. **Cache:** Valkey / Redis (`redis` feature enabled in `Cargo.toml`; set `CACHE_STORE=redis` in production). On one server, `CACHE_STORE=database` works too. The default, `memory`, does not: the links of "Esqueci minha senha" and the request limits live in the cache, and every process logs a warning ([ADR 0062](adr/0062-user-lifecycle-revocation-sod.md)).
3. **Queue:** Laravel Cloud Managed Queue / SQS (`sqs` feature enabled in `Cargo.toml`; set `QUEUE_CONNECTION=sqs` in production).
4. **Object Storage:** private S3-compatible buckets for the Vault (`vault`), firm logos and favicons (`public_site_assets`), filing proofs (`filing_proofs`), and case expense receipts (`case_expense_receipts`). See [Object storage](#object-storage) below.
5. **Inertia SSR:** Enable the **Inertia SSR** toggle (`INERTIA_SSR=true`) so public website pages render server-side for SEO.
6. **Scheduler:** Enable the **Scheduler** toggle so `schedule:work` runs scheduled jobs (deadline alerts, publication capture, stagnation checks, CRM follow-ups).
7. **Custom Domain:** Attach the firm's institutional domain (e.g., `silvasouza.com.br`) and store its lowercase hostname in `firms.domain`. `firm:create` stores it for a new firm. Unknown hosts get 400 ([Proxy and hosts](#proxy-and-hosts)); public pages and intake return 404 on a served host that belongs to no firm. The `/up` health check answers on every host.

## Object storage

Container disks on Laravel Cloud are wiped on each deploy, so the `vault`, `public_site_assets`, `filing_proofs`, and `case_expense_receipts` disks must not stay local there. **In production the web server refuses to start while any of them is on a local disk.**

On a server whose disk survives a deploy, `DURABLE_FILES_ON_LOCAL_DISK=accepted` allows it. Every production process then logs a warning with the names of the disks: those files are lost with the disk, so [back them up](#backups-and-restore).

Otherwise pick one option per disk:

- **Laravel Cloud bucket:** attach a bucket and name its disk `vault`, `public_site_assets`, `filing_proofs`, or `case_expense_receipts`. It takes priority over the variables below.
- **Another S3-compatible store:** set the variables below. ActaZ does not use AWS (owner, 2026-12-23); the variables keep their `AWS_` names because S3 clients use them everywhere.

| Disk | Driver variable | Bucket variable |
| --- | --- | --- |
| `vault` ([ADR 0047](adr/0047-vault.md)) | `VAULT_STORAGE_DRIVER=s3` | `VAULT_S3_BUCKET` |
| `public_site_assets` ([ADR 0059](adr/0059-multi-tenant-website-theming.md)) | `PUBLIC_SITE_ASSETS_STORAGE_DRIVER=s3` | `PUBLIC_SITE_ASSETS_S3_BUCKET` |
| `filing_proofs` ([ADR 0015](adr/0015-filing-proofs-and-segregation.md)) | `FILING_PROOFS_STORAGE_DRIVER=s3` | `FILING_PROOFS_S3_BUCKET` |
| `case_expense_receipts` | `CASE_EXPENSE_RECEIPTS_STORAGE_DRIVER=s3` | `CASE_EXPENSE_RECEIPTS_S3_BUCKET` |

All four S3 disks share `AWS_DEFAULT_REGION`, `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, and the optional `AWS_ENDPOINT` and `AWS_USE_PATH_STYLE_ENDPOINT`. Any value other than `s3` for a driver keeps the local disk.

**Region and address.** `AWS_DEFAULT_REGION` is required when a driver is `s3`: an empty value gives an empty region. Use the region name and the `AWS_ENDPOINT` address that the store documents.

**All four buckets stay private:** `vault`, `filing_proofs`, and `case_expense_receipts` hold confidential legal evidence and encrypted client files served only through authorised handlers; for `public_site_assets`, the app streams each logo and favicon itself, so no public-read policy or public URL is needed (the database stores only the relative key `firms/{firm_id}/{logo|favicon}-{uuid}.png`).

**`FILESYSTEM_DISK`.** It only sets the default disk. None of the dedicated disks (`vault`, `public_site_assets`, `filing_proofs`, `case_expense_receipts`) follow it, so `FILESYSTEM_DISK=s3` does not move them; configure each one with a Laravel Cloud bucket or its `*_STORAGE_DRIVER=s3` and `*_S3_BUCKET` variables above.

### Copying existing local site assets to the bucket

Do this once, after the bucket exists and before pointing production at it. Copy the contents of `storage/app/public/site-assets/` to the bucket root, keeping the `firms/{firm_id}/...` keys:

Run the command on a machine that still holds the old files. A Laravel Cloud container disk is wiped on each deploy, so copy before the next deploy; if nothing remains there, there is nothing to copy. First preview with `--dryrun`, then run it for real. The sync never deletes (no `--delete`), so it is safe to rerun.

```sh
aws s3 sync storage/app/public/site-assets/ s3://<public-site-assets-bucket>/ --endpoint-url <store-address> --region <region> --dryrun
aws s3 sync storage/app/public/site-assets/ s3://<public-site-assets-bucket>/ --endpoint-url <store-address> --region <region>
```

The database paths need no change. Then set the two `PUBLIC_SITE_ASSETS_*` variables, redeploy, and open a firm's public site and ADM site settings to check the logo and favicon load.

## Production Environment Checklist

- `APP_ENV=production`, `APP_DEBUG=false`, strong `APP_KEY`. Only `local`, `testing` and `staging` leave the rules of production. Any other name, such as `prod`, keeps them and logs a warning.
- `APP_URL` with `https`, and `TRUSTED_PROXIES` when a proxy is in front ([Proxy and hosts](#proxy-and-hosts))
- `MAIL_MAILER` and `MAIL_FROM_ADDRESS` set ([E-mail delivery](#e-mail-delivery))
- `INERTIA_SSR=true`
- Serve the ERP over HTTPS so Inertia can encrypt its history with Web Crypto.
- `LLM_PROVIDER` and `WHATSAPP_PROVIDER` configured with production secrets in Laravel Cloud environment variables (never in git). With `WHATSAPP_PROVIDER=fake`, the app starts and logs a warning that WhatsApp delivers nothing.
- **ActaZ marketing host (#210):** set `ACTAZ_MARKETING_HOST` (e.g., `actaz.com.br`) and, if different from `https://<ACTAZ_MARKETING_HOST>`, `ACTAZ_MARKETING_ORIGIN` (no trailing slash). `ACTAZ_MARKETING_ALLOW_INDEXING` defaults to `true` only when `APP_ENV=production` and `false` otherwise (adding `X-Robots-Tag: noindex, nofollow` and `Disallow: /` in `robots.txt` on non-production hosts). Keep `INERTIA_SSR=true` so `Marketing/*` pages render server-side for SEO and social-sharing crawlers.
- **Marketing SEO and Google Search Console:** production values are `ACTAZ_MARKETING_HOST=actaz.com.br`, `ACTAZ_MARKETING_ORIGIN=https://actaz.com.br` and `APP_ENV=production` (indexing on). `www.actaz.com.br` is routed to the app and answers with a 301 to the canonical origin (path and query kept), so point both names at it and issue a certificate for both. The host also serves `/sitemap.xml`, `/robots.txt` and `/llms.txt` (llmstxt.org; `noindex` when indexing is off). The recommended Search Console setup is a **Domain property verified by a DNS TXT record**, then submit `https://actaz.com.br/sitemap.xml`. Only if an HTML-tag verification is needed, set `ACTAZ_GOOGLE_SITE_VERIFICATION` to the token and the marketing pages emit `<meta name="google-site-verification">`. The sitemap has no `<lastmod>`, because no truthful per-page date exists to derive.

## Backups and restore

A backup is only useful together with the key material that opens it. Back up all of the following (ADR [0015](adr/0015-filing-proofs-and-segregation.md), [0047](adr/0047-vault.md)):

| What | Where it lives | Notes |
| --- | --- | --- |
| PostgreSQL database | Laravel Cloud Serverless PostgreSQL | Includes pgvector data. Many columns are encrypted with `APP_KEY`. |
| Vault objects | Private `vault` bucket (locally `storage/app/private/vault`) | Ciphertext only (AES-256-GCM). Filing proofs live here too once migrated. |
| Legacy filing proofs | Private `filing_proofs` bucket (locally `storage/app/filing-proofs`) | Only proofs not yet moved by `vault:migrate-filing-proofs`. |
| Case-expense receipts and site assets | `case_expense_receipts` and `public_site_assets` disks | Receipts are encrypted; site assets are public logos and favicons. |
| Key material | `APP_KEY` and `APP_PREVIOUS_KEYS` | Without them the database columns and every Vault file key are unreadable. |

**Encryption.** Database backups are encrypted at rest by the managed platform. Any copy taken by hand (`pg_dump`) must be encrypted before it leaves the machine, for example with `age` or `gpg`, and handled as client data. Vault objects are already encrypted by the application, so a bucket copy exposes no content, but it is still access-controlled.

**Keys are stored apart from the backups.** Keep `APP_KEY` and `APP_PREVIOUS_KEYS` in the platform's secret store and in an offline copy held by the owner (a password manager or sealed record). Never put them in the same bucket, account or archive as the database dump or the Vault copy, and never in git.

**`APP_KEY` rotation order.** Set the new `APP_KEY`, move the old key into `APP_PREVIOUS_KEYS`, and run `./target/release/app sealed:rotate-keys` **before serving traffic** under the new key. `sealed:rotate-keys` re-encrypts ciphertexts still under a previous key and recomputes every blind index — including `contact_match_keys` and WhatsApp `phone_hash` (required for capture, WhatsApp, and portal lookups under the new key). Keep the old key in `APP_PREVIOUS_KEYS` until every backup that needs it has expired.

### Targets

| Target | Value | Basis |
| --- | --- | --- |
| RPO (maximum data loss) | 24 hours for the first release; 15 minutes once point-in-time recovery is confirmed | Daily snapshot is the floor. Deadlines, filing proofs and consent records make a day of loss costly, so aim for point-in-time recovery. |
| RTO (time to serve again) | 4 hours | Restore the database, reattach the Vault bucket, set the key material, run `migrate --force` and `db:seed --force`, check `/up`. |

Both are targets, not measured platform guarantees. The local drill below proves the procedure and gives a lower bound on restore time for a small database; it says nothing about production size.

**To verify once a Laravel Cloud environment exists** (Shippo): automated backup schedule and retention for Serverless PostgreSQL, whether point-in-time recovery is available and its window, how a restore is started (in place or into a new database), whether the object storage buckets have versioning or backup, and where the platform keeps its backup encryption keys. Record the answers here and update the RPO and RTO above.

### Restore drill

Run `scripts/restore-drill.sh` monthly and after any change to backups, storage or encryption, and log the result in [docs/ops/restore-drills.md](ops/restore-drills.md).

```sh
APP_KEY=<key that sealed the source> APP_BIN=./target/debug/app \
  VAULT_DIR=storage/app/private/vault \
  scripts/restore-drill.sh 'postgres://user@host/actaz_wt_<n>?host=/var/run/postgresql' actaz_wt_<n>_restore
```

The script dumps the source with `pg_dump -Fc`, restores it into a new scratch database, and checks that row counts match in every public table, that no migration is pending, that one Vault object decrypts with the key material (checking its size and SHA-256), and that no row links to a record of another firm. It holds no secrets: the connection comes from the source URL and the key from the environment. It refuses the `actaz` database as a target, refuses a target that exists, and drops the target after a pass (`KEEP_TARGET=1` keeps it). The source of a drill is a seeded `actaz_wt_<n>` database, never `actaz`. The Vault check needs `python3` with the `cryptography` package and at least one uploaded Vault document in the source.

## Load balancer / idle timeout

`laravel-rust` closes a connection that sends no request for **75 seconds** (the `SERVER_IDLE_TIMEOUT` environment variable, in seconds; `0` disables it). Active requests, event streams and WebSocket upgrades stay open. See [ADR 0074](adr/0074-laravel-rust-0-3-0-upgrade.md).

Any proxy or load balancer in front of `serve` must use an **upstream idle timeout (or keep-alive timeout) below 75 seconds**. Otherwise the proxy can reuse a connection the server is already closing and return intermittent 502 errors. Leave `SERVER_IDLE_TIMEOUT` at its default of 75 unless the proxy's value cannot be lowered. In that case raise `SERVER_IDLE_TIMEOUT` above the proxy value.

On Laravel Cloud, check in the environment's networking or load balancer settings (or with Laravel Cloud support) that the upstream keep-alive/idle timeout is below 75 seconds, and that `SERVER_IDLE_TIMEOUT` is not set to a lower value in the environment variables. Laravel Cloud's own timeout is not documented here: **verify it before the first deploy** and write the confirmed value in this section.

**Slow uploads (since 0.4.0):** a request body that arrives slower than 16 KB per 60 seconds gets a 408 (`SERVER_BODY_TIMEOUT`, in seconds; `0` turns it off). Keep the default.

**First deploy with `laravel-rust` 0.5.0:** "remember me" cookies from before stop working, so these people sign in once more. See [ADR 0092](adr/0092-laravel-rust-0-5-0-upgrade.md).
