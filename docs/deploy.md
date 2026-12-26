# Deploying ActaZ on a server of your own

ActaZ runs on **one Linux server** with Debian 12 or 13, or Ubuntu 24.04, 2 to 4 GB of memory and an x86_64 processor. The scripts are in [`deploy/server/`](../deploy/server) and need nothing from a cloud provider. The decisions are in [ADR 0094](adr/0094-one-server.md). For the first firm, follow the [checklist of the first day](ops/first-day.md).

```text
visitors ──https──> Caddy ──> actaz-web ───────> PostgreSQL 18 + pgvector
                      │         │  └─ actaz-ssr (public websites, Node.js)      │
                      │         └──> files in /var/lib/actaz/storage            ├── every 4 hours, encrypted ─> bucket
           maintenance page     actaz-worker, actaz-scheduler ──────────────────┘
```

| Where | What |
| --- | --- |
| `/opt/actaz/current` | The release in use, a link into `/opt/actaz/releases` |
| `/opt/actaz/server` | The scripts of `deploy/server`; the command is `actaz` |
| `/etc/actaz/actaz.env` | The [environment](#environment) of ActaZ. Only root reads it |
| `/etc/actaz/backup.env` | The settings of the [backup](#backups-and-restore). ActaZ itself cannot read them |
| `/var/lib/actaz/storage` | Vault, receipts, filing proofs and site assets |
| `/etc/caddy/actaz.d` | One file for each host name |

`sudo actaz` lists all commands, and `sudo actaz status` shows whether everything runs. The logs: `sudo journalctl -u 'actaz-*'`.

## Build a release

A small server cannot compile ActaZ. GitHub Actions does: start the workflow **Server release** by hand on `main` (Actions → Server release → Run workflow). It takes only commits of `main`. Then, on your own computer:

```sh
gh run download <run id> --name actaz-server-release
scp actaz-*.tar.zst actaz-*.tar.zst.sha256 <user>@<server>:      # at Google Cloud: see the next section
```

The archive holds the program, the built frontend, the SSR bundle with the official Node.js, and the server scripts. It holds no secret. `deploy/server/package.sh` packs it.

## At Google Cloud

The server of ActaZ is there ([ADR 0094](adr/0094-one-server.md)). Values in `<...>` are yours. The person who runs this owns both projects: `<project>` for the server, and `<backup project>` for the bucket, so that losing the first does not lose the backups.

```sh
gcloud config set project <project>
gcloud services enable compute.googleapis.com iap.googleapis.com oslogin.googleapis.com storage.googleapis.com
R=southamerica-east1

# An own network. The default one lets the whole internet reach port 22, so it goes away.
gcloud compute firewall-rules list --filter='network~/default$' --format='value(name)' | xargs -r gcloud compute firewall-rules delete --quiet
gcloud compute networks delete default --quiet
gcloud compute networks create actaz --subnet-mode=custom
gcloud compute networks subnets create actaz --network=actaz --region=$R --range=10.10.0.0/24
gcloud compute firewall-rules create actaz-web --network=actaz --allow=tcp:80,tcp:443,udp:443 --source-ranges=0.0.0.0/0
gcloud compute firewall-rules create actaz-ssh --network=actaz --allow=tcp:22 --source-ranges=35.235.240.0/20

# The server. It gets no service account: whoever takes it over must not reach the project.
gcloud compute addresses create actaz --region=$R
gcloud compute instances create actaz --zone=$R-b --machine-type=e2-small \
  --image-family=debian-13 --image-project=debian-cloud --boot-disk-size=30GB --boot-disk-type=pd-balanced \
  --subnet=actaz --address=actaz --no-service-account --no-scopes \
  --metadata=enable-oslogin=TRUE --shielded-secure-boot --deletion-protection

# The bucket for the backup, and an account that may use only its objects.
B=<backup project>
gcloud services enable storage.googleapis.com iam.googleapis.com --project=$B
gcloud storage buckets create gs://<bucket> --project=$B --location=$R --uniform-bucket-level-access --public-access-prevention --soft-delete-duration=30d
gcloud iam service-accounts create actaz-backup --project=$B
gcloud storage buckets add-iam-policy-binding gs://<bucket> \
  --member=serviceAccount:actaz-backup@$B.iam.gserviceaccount.com --role=roles/storage.objectAdmin
gcloud storage hmac create actaz-backup@$B.iam.gserviceaccount.com --project=$B     # shows the secret only once
```

- **35.235.240.0/20** is Google's sign-in tunnel (IAP). A person needs the roles `roles/iap.tunnelResourceAccessor` and `roles/compute.osAdminLogin`, and a second factor on the Google account.
- **Sign in and copy files** through the tunnel; plain `ssh` and `scp` do not reach the server:

  ```sh
  gcloud compute ssh actaz --zone=southamerica-east1-b --tunnel-through-iap
  gcloud compute scp actaz-*.tar.zst actaz-*.tar.zst.sha256 actaz:. --zone=southamerica-east1-b --tunnel-through-iap
  ```

- **In `backup.env`:** `RESTIC_REPOSITORY=s3:https://storage.googleapis.com/<bucket>`, the access id and the secret of the HMAC key, and `AWS_DEFAULT_REGION=southamerica-east1`.

## A new server

You need a server, a domain that points to it, and a private bucket for the backup, better with another provider or in another project than the server. Unpack a release and run its install script:

```sh
sudo apt-get install -y zstd
sha256sum -c actaz-<version>.tar.zst.sha256
tar --zstd -xf actaz-<version>.tar.zst
sudo actaz-<version>/deploy/server/install.sh
```

The script can run again and keeps keys, settings, data and hosts. After an interrupted deploy, rollback or restore it refuses until `sudo actaz recover`. It sets up:

- the system user `actaz`, the folders, and the two environment files with a new `APP_KEY` and a new backup password;
- PostgreSQL 18 with pgvector, reached only through its Unix socket. The role `actaz` belongs to the system user `actaz`, so there is no database password, and it has no special rights ([Database role](#database-role));
- the systemd services with memory limits. They start again by themselves after an error and after a restart of the server;
- Caddy, which gets and renews the certificates;
- the firewall: only SSH, 80 and 443 are open. Your SSH port is opened first. **A firewall of the cloud provider is separate:** open 80 and 443 there too (TCP, and UDP 443 for HTTP/3);
- security updates every night at about 01:50 in São Paulo, with a restart at 02:30 when an update needs one. Both wait for a deploy, a backup or a restore that is running, and those wait for an update;
- 2 GB of swap, when the server has none. All memory limits together, with PostgreSQL and the largest nightly job, stay below 2 GB of memory plus this swap.

It does not change how SSH works. Allow only keys there, no passwords.

Then fill in both files, copy the keys, and deploy:

```sh
sudoedit /etc/actaz/actaz.env      # the empty lines at the top
sudoedit /etc/actaz/backup.env     # the bucket and ALERT_EMAIL
sudo actaz check-env
sudo actaz deploy actaz-<version>.tar.zst
sudo actaz add-host erp.example.com.br        # the host of APP_URL
sudo actaz backup-init && sudo actaz backup && sudo actaz drill
```

`backup-init` also turns on the backup every four hours. Until then nothing is saved. On a server that replaces a lost one, do not run it: [restore](#restore) instead.

**Copy `APP_KEY` and `RESTIC_PASSWORD` to your password manager now.** They exist only on this server. Without the first, the Vault and the encrypted columns cannot be read; without the second, no backup can.

## First firm (#486)

The decisions behind this section are in [ADR 0090](adr/0090-first-production-start.md). Point the firm's domain at the server, then:

```sh
sudo actaz add-host silvasouza.com.br --www
sudo actaz run firm:create \
  --name "Silva & Souza Advogados" --slug silva-souza --domain silvasouza.com.br \
  --admin-name "Marina Souza" --admin-email marina@silvasouza.com.br
```

The administrator opens the link in the e-mail (`https://<firm domain>/convites/...`) within 7 days, chooses a password and is signed in. Then the firm fills in and turns on [its public website](#the-public-website-of-a-firm-495).

**`firm:create`** creates the firm, its default categories, checklists and rules, and the invitation in one transaction. When a value is wrong, the slug or domain is taken, or the e-mail cannot be sent, it says so and creates nothing. If the e-mail already has an ActaZ account, the person accepts with the password of that account.

`--print-invite-link` prints the link and sends no e-mail. **The link is secret:** whoever opens it first becomes administrator. Do not use the option where the output is recorded.

**`firm:invite`** invites the first administrator again, when the invitation expired or had a wrong address or name:

```sh
sudo actaz run firm:invite --slug silva-souza
sudo actaz run firm:invite --slug silva-souza \
  --admin-name "Marina Souza" --admin-email marina.souza@silvasouza.com.br
```

To correct only the name, give it with the same address. The old link stops working at once. The command follows the rules of `firm:create` for e-mail and `--print-invite-link`, and is refused as soon as somebody has accepted an invitation of the firm. From then on, its administrators invite people under Administração → Usuários & Perfis.

## Deploy

```sh
sudo actaz deploy actaz-<version>.tar.zst
```

1. Checks the SHA-256 sums, the content of the archive, the free disk, the environment, and that the program runs here. Until this point the old release serves, and an error changes nothing.
2. Stops the scheduler and the worker (a running job gets up to 5 minutes), shows visitors a maintenance page, and stops the web server.
3. Saves the database on the server, runs `migrate --force` and `db:seed --force`, and starts the new release.
4. Asks `/up` and the login page. When both answer, the release is accepted and visitors can come in again.
5. Starts the worker and the scheduler, and looks whether they stay up.

**When step 3 or 4 fails, the script goes back by itself:** it puts back the database from step 3 and starts the release from before. Migrations only go forward and may drop columns that the old program reads, so the program alone would not be enough. Nothing is lost, because no visitor could write.

**When step 5 fails, nothing is put back:** the worker may have sent e-mails already, and an older database would send them again. The command says so and ends with an error. ActaZ is open; e-mails, reminders and imports wait. Deploy a corrected release, or go back with `actaz rollback`.

**A lost connection does no harm.** Deploy, rollback, restore and recover run as a service of their own; follow one with `sudo journalctl -fu actaz-task`. If the server itself stops in the middle, visitors keep seeing the maintenance page, the worker stays off, and backup, deploy and restart refuse. `sudo actaz status` says what was interrupted, and `sudo actaz recover` undoes a deploy, or finishes a rollback or a restore. `sudo actaz recover --undo` goes back to the data from before a rollback or a restore instead.

`db:seed --force` is part of every deploy: it grants new permissions to the access profiles and gives existing firms new default categories. It creates no firm and no user in production.

Visitors see the maintenance page for about a minute, longer with a large database. **Do not deploy between 01:00 and 06:30 in São Paulo:** the backup, the updates and the import of publications run then, and a stopped import does not continue by itself.

**An error that shows only later:** `sudo actaz rollback`. When the last deploy had no migration, only the program changes back. Otherwise the command explains what would be lost and asks for `--lose-data`; a corrected release is almost always better. **`--lose-data` can send messages again:** e-mails and WhatsApp messages that waited in the older database go out once more, even if they were sent since.

When a release has other server files, the deploy says so: run its `install.sh` again.

## Environment

[`actaz.env.template`](../deploy/server/actaz.env.template) lists every variable, with what it does. `check-env.sh` runs before each start of the web server, the worker and the scheduler, and at every deploy. ActaZ does not start with a missing or unsafe value. The message names the variable and never shows its value. `sudo actaz check-env` also finds misspelled names. After a change: `sudo actaz restart`.

- `APP_ENV=production`, `APP_DEBUG=false`, a random `APP_KEY`, `APP_URL` with `https`.
- `CACHE_STORE=database`: the default, `memory`, gives each process its own locks and limits, and loses the links of "Esqueci minha senha" at a restart. Redis and SQS are not needed.
- `INERTIA_SSR=true`: `actaz-ssr` renders the public websites for search engines. If it stops, the pages still work in the browser.
- **ActaZ marketing host (#210):** set `ACTAZ_MARKETING_HOST` (`actaz.com.br`) and, if it differs from `https://<ACTAZ_MARKETING_HOST>`, `ACTAZ_MARKETING_ORIGIN` without a trailing slash. Search engines may index it unless `ACTAZ_MARKETING_ALLOW_INDEXING=false`. The app itself answers `www.actaz.com.br` with a redirect; `add-host actaz.com.br --www` does the same.
- **Google Search Console:** use a Domain property with a DNS TXT record, then submit `https://actaz.com.br/sitemap.xml`. Only for a verification by HTML tag, set `ACTAZ_GOOGLE_SITE_VERIFICATION`.

## The public website of a firm (#495)

A firm's website shows only what the firm has published ([ADR 0091](adr/0091-own-public-website.md)). While it is off, the domain shows the login page, the client portal and the privacy notice; every other public page answers 404, and `robots.txt` disallows everything.

An administrator of the firm opens **Identificação pública do site** (`/adm/site-identity`) and

1. saves the responsible lawyer or firm, the OAB registrations and a privacy contact. Without them the website cannot be turned on and accepts no messages;
2. saves the content (the phone and address of the firm's record are filled in the first time, but not public before that): phone, e-mail, address, office hours, practice areas, and the lawyers who agreed to be shown. An empty field does not appear on the website. A published address also shows a Google map on the contact page;
3. chooses the colours and fonts and uploads a logo and an icon. Without them, the website shows the firm's initials;
4. turns on **Site público** and checks every page. While it is on, the data of step 1 can be changed but not removed.

Firms that existed before this version keep their website on, but it shows only their name, public identity, logo and colours until they save the content. The demo firm gets its content back from `db:seed`: `actaz deploy` runs it.

## Demo accounts

`db:seed` creates the demo firm and its accounts only with `APP_ENV=local` or `testing`. Versions before #486 created them everywhere, with a public password. In production, the web server refuses to start while one of them can sign in with that password.

**Before the update, while the old version still runs,** look for these accounts under Administração → Usuários & Perfis:

- When a real person uses one, that person changes its password. The check looks for the demo password only.
- When a firm has no other administrator, invite one with a real address and wait until the invitation is accepted. The SQL below closes the demo accounts, and no command makes another administrator in a firm that already has members.

Then close the accounts that are left, before or after the update (`sudo -u postgres psql actaz`):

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
sudo actaz run user:reset-2fa --email maria@example.com --reason "Lost phone. Confirmed by a call to the number in the contract."
```

1. **First check who is asking.** Call a number that you already know from the contract. An e-mail alone is not enough: whoever reads the mailbox could
   also ask for a new password, and the second factor would be the only thing that still keeps them out.
2. Write in the reason how you checked. It stays in the activity log of the firm, so put no document number in it.
3. The command deletes the key and the recovery codes, ends every session and sends an e-mail to the person. The password does not change.
4. Ask the person to turn the two-step login on again at once, and to keep the recovery codes away from the phone.

## E-mail delivery

- **`MAIL_MAILER`** is `resend`, with `RESEND_API_KEY` from [Resend](https://resend.com). ActaZ has no other mailer: SMTP does not exist in laravel-rust, and `ses` is AWS, which ActaZ does not use. The default, `log`, delivers nothing and writes the e-mails, with their secret links, to the log, so `check-env.sh` refuses it.
- **`MAIL_FROM_ADDRESS`** and **`MAIL_FROM_NAME`**: the sender. The default address is `hello@example.com`, which mail services refuse. Use an address of a domain that your mail service has verified.
- Links in e-mails and the webhook address for the payment provider use the domain of the firm, or `APP_URL` for a firm without a domain. In production they are always `https`, with the port of an `https` `APP_URL`. **A test server with a copy of the production database** would therefore send people to the production server: change `firms.domain` in the copy before the first start, and use the log mailer there.

## Proxy and hosts

Caddy is the only way in. `sudo actaz add-host <host>` serves a host name and gets its certificate; the name must already point to the server. `--www` also takes `www.<host>` and sends its visitors to `<host>`, because ActaZ does not serve `www.` itself. `sudo actaz hosts` lists the names. Caddy takes orders only through a socket that root and Caddy can open. Global options of Caddy, such as another certificate authority for a test, go into `/etc/caddy/actaz-options.d/*.caddy`; `install.sh` overwrites the `Caddyfile`.

- **`TRUSTED_PROXIES=127.0.0.1,::1`** trusts only this Caddy. Without it, all visitors have the address of the proxy: one person's wrong passwords lock the login for everybody, the audit records are useless, and ActaZ does not see `https`.
- **Refused values:** an entry that is no address stops the program, and so does an IPv4 address in IPv6 form (`::ffff:10.0.0.1`; write `10.0.0.1`). `*`, IPv4 networks larger than `/8` and IPv6 networks larger than `/16` stop the web server.
- **With Cloudflare or another proxy in front,** every visitor has an address of that proxy until both sides know it: add its published networks to `TRUSTED_PROXIES`, and let Caddy trust them (`servers { trusted_proxies static <networks> }` in `actaz-options.d`). Keep both lists up to date.
- **What ActaZ expects from a proxy,** and Caddy does: it keeps the `Host` header, adds the client's address to `X-Forwarded-For`, and sets `X-Forwarded-Proto`. A request whose `X-Forwarded-Host` is not equal to `Host` gets 400.
- **Hosts:** ActaZ answers for the host of `APP_URL` and its subdomains, the marketing host, and the domain of every firm. Any other host gets 400, except for `/up`. The domains are kept in memory for a minute: a new firm works at once or a second later, and a domain that a firm gives up is served for up to a minute.
- **`APP_URL`** must be `https`. The session cookies are `Secure` because of it, not because of the proxy headers.
- Caddy keeps no list of visits, and addresses of pages are removed from its error log, because they can hold secret links.

## Load balancer / idle timeout

`laravel-rust` closes a connection that sends no request for **75 seconds** ([ADR 0074](adr/0074-laravel-rust-0-3-0-upgrade.md)). A proxy in front must close its idle connections earlier, or visitors get occasional 502 errors. The `Caddyfile` sets 60 seconds; the default of Caddy, 2 minutes, would be wrong. Leave `SERVER_IDLE_TIMEOUT` unset.

**Slow uploads:** a request body that arrives slower than 16 KB per 60 seconds gets a 408 (`SERVER_BODY_TIMEOUT`, in seconds; `0` turns it off). Keep the default.

## Old servers that do not answer (#491)

ActaZ offers a post-quantum key exchange to every server it calls. Its first message is about 1.2 kB longer, and some old servers and firewalls, for example of a court or a city, drop it. **Sign:** a timeout or a reset for this one server, not a certificate error, while other servers answer.

- **`TLS_CLASSICAL_KEY_EXCHANGE`**: default `false`; leave it unset. With `true`, ActaZ offers the older key exchange only, to all servers. Run `sudo actaz restart` afterwards, because every process reads it when it starts. Certificates are checked as before. Connections to object storage and SQS do not follow it.
- While it is on, production logs a warning at each start. A value other than `true` or `false` stops the start.
- Background: [ADR 0093](adr/0093-aws-lc-rs.md).

## Required setup for website intake (#115)

**After upgrading, each existing firm must complete ADM → Identificação pública do site before its contact form, booking form, and assistant reopen.** An Administrator must save the responsible lawyer's or society's name, at least one OAB registration with UF, and a public email or phone that receives requests to revoke consent. The public Privacy page lists the configured channels. The migration leaves this setting empty. Verify the published details and all three intake surfaces after saving. See [ADR 0026](adr/0026-public-site-identity-gate.md).

## PDF files (#440, #467)

Invoices and drafts are drawn by the `actaz-pdf` Cloudflare Worker (`deploy/cloudflare-pdf`, [ADR 0088](adr/0088-pdf-engine.md)), deployed as described in [its README](../deploy/cloudflare-pdf/README.md).

The Worker draws with [blood-pdf](https://github.com/luisfelipeluis49/blood-pdf). The Workers Free plan allows 10 ms of CPU per request. Documents of up to about ten pages stay under it. Longer ones go over it; all were answered in the tests on Cloudflare, but the plan does not promise that ([ADR 0088 section 9](adr/0088-pdf-engine.md)). When a new version of the app changes what it sends to the Worker, deploy the Worker first.

Set in `actaz.env`:

- `PDF_SERVICE_URL`: the Worker address, without a path. It must be `https`; `http` is accepted only for this machine.
- `PDF_SERVICE_TOKEN`: the same value stored in the renderer's token secret.

Without them the app runs, and asking for a PDF answers 503 and logs which setting is wrong.

## WhatsApp (#519)

Each firm saves its own account and token at `/adm/whatsapp`, which also lists the steps at Meta ([ADR 0057](adr/0057-whatsapp-cloud-api-onboarding.md)). The server has the settings of the one ActaZ app:

- `WHATSAPP_PROVIDER=meta`. Without it ActaZ calls nothing at Meta, and WhatsApp delivers nothing.
- `WHATSAPP_APP_SECRET`: the App Secret of the Meta app. It proves that a webhook comes from Meta.
- `WHATSAPP_VERIFY_TOKEN` (optional): a second verify token for the callback address.
- `WHATSAPP_GRAPH_BASE_URL` (optional): leave it unset. The default is the version that the program was tested with.

The callback address at Meta is `https://<the ERP host>/webhooks/whatsapp`.

### The Graph API version

Meta ends every version. ActaZ uses **v25.0, which works until 29 July 2028** ([Meta's changelog](https://developers.facebook.com/documentation/development/graph-api/changelog), read on 2026-12-25). From 60 days before (30 May 2028), `check-env.sh` warns at every start, at every deploy and with `sudo actaz check-env`. A server that runs for weeks without one of these shows nothing, so also run it by hand in that time.

What to do then:

1. Read the Graph API changelog and the [WhatsApp changelog](https://developers.facebook.com/documentation/business-messaging/whatsapp/changelog) for every version after the one in use. Check the calls of `src/services/whatsapp/meta/` and the webhook fields of `webhook/`.
2. Change the default in `src/config/services.rs`, the dates in `deploy/server/check-env.sh` and this section. Run the tests, release and deploy.
3. A server that sets `WHATSAPP_GRAPH_BASE_URL` keeps the old version: remove the line, then `sudo actaz restart`.

**Meta also changes the account model.** The WhatsApp Business Account is split into a "WhatsApp account" (numbers) and a "Messaging account" (templates, billing, webhooks); the `waba_id` that ActaZ saves is the Messaging account. From the first half of 2028, calls that name a phone number ID must use the WhatsApp account ID instead ([Meta](https://developers.facebook.com/documentation/business-messaging/whatsapp/account-model-evolution/onboarding)). ActaZ does not do that yet. Plan the change in 2027, before the version above ends.

## Database role

`DATABASE_URL` must use a role that is **not a superuser** and, ideally, has no `BYPASSRLS` or `CREATEROLE`. The role may own its tables: it is also the migration role. In production, when the app serves HTTP, it refuses to start for a superuser role and logs a warning for `BYPASSRLS` or `CREATEROLE`. `migrate` and `db:seed` skip the check. `install.sh` creates such a role. The web server waits up to 30 seconds for the database and then refuses to start, so the service manager should start it again. See [ADR 0076](adr/0076-database-role-least-privilege.md).

## Sessions (#472)

Set nothing: sessions live in the `sessions` table, with their content encrypted ([ADR 0062](adr/0062-user-lifecycle-revocation-sod.md), amendment of 2026-12-23). In production the web server refuses to start with `SESSION_DRIVER=cookie`, `file` or `memory`, because a logout does not end such a session safely. `migrate`, `db:seed` and the workers skip this check.

- **First deploy with this change:** the table already exists, so there is no migration. Sessions in old cookies stop working, so everybody signs in once. A browser with "remember me" is signed in again by itself, unless a firm of the person has a session limit (below).
- `SESSION_DRIVER=redis` starts, but turning 2FA on or off does not end the open sessions of other devices there. The same happens with another `SESSION_TABLE` or `SESSION_CONNECTION`. Leave all three unset.
- `SESSION_LIFETIME` (minutes without a request, 120 by default) also decides when a row counts as expired. The `retention.apply` job deletes expired rows daily, so it needs the scheduler and a queue worker.
- **Session limits (#476):** an idle limit or a maximum session age in `/adm/seguranca` also ends "remember me" for the members of the firm. They type the password after `SESSION_LIFETIME` without a request, even when the limit is longer. There is no migration. A login that waits for its 2FA code during the deploy starts again.
- Leave `SESSION_ENCRYPT` unset. `false` stores the session content as readable text.

## Object storage

**The files are on the disk of the server** (`DURABLE_FILES_ON_LOCAL_DISK=accepted`) and in its backup. Without that value the web server refuses to start while a disk is local. Every production process logs a warning with the names of the disks; on this server it is expected.

Object storage is possible instead, for each disk. **Those files are then not in the backup:** give the bucket a soft delete of at least 30 days. ActaZ does not use AWS (owner, 2026-12-23); the variables keep their `AWS_` names because S3 clients use them everywhere.

| Disk | Folder on the server | Driver variable | Bucket variable |
| --- | --- | --- | --- |
| `vault` ([ADR 0047](adr/0047-vault.md)) | `storage/app/private/vault` | `VAULT_STORAGE_DRIVER=s3` | `VAULT_S3_BUCKET` |
| `public_site_assets` ([ADR 0059](adr/0059-multi-tenant-website-theming.md)) | `storage/app/public/site-assets` | `PUBLIC_SITE_ASSETS_STORAGE_DRIVER=s3` | `PUBLIC_SITE_ASSETS_S3_BUCKET` |
| `filing_proofs` ([ADR 0015](adr/0015-filing-proofs-and-segregation.md)) | `storage/app/filing-proofs` | `FILING_PROOFS_STORAGE_DRIVER=s3` | `FILING_PROOFS_S3_BUCKET` |
| `case_expense_receipts` | `storage/app/private/case-expense-receipts` | `CASE_EXPENSE_RECEIPTS_STORAGE_DRIVER=s3` | `CASE_EXPENSE_RECEIPTS_S3_BUCKET` |

All four share `AWS_DEFAULT_REGION`, `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `AWS_ENDPOINT` and the optional `AWS_USE_PATH_STYLE_ENDPOINT`, with the values that the store documents. All four buckets stay private: the app itself delivers every file, also logos. To move existing files, stop ActaZ, copy the content of the folder to the root of the bucket with the same keys, set the variables, and run `sudo actaz restart`. `FILESYSTEM_DISK` moves none of them.

## Backups and restore

Every four hours (01:00, 05:00, 09:00 and so on in São Paulo), [restic](https://restic.net) sends an encrypted copy to a private S3-compatible bucket:

| What | Notes |
| --- | --- |
| The database | One dump of one moment, with the number of rows of every table |
| `/var/lib/actaz/storage/app` | All four [disks](#object-storage). The Vault files are encrypted by ActaZ and by the backup |
| **Not** `APP_KEY`, `APP_PREVIOUS_KEYS`, `RESTIC_PASSWORD` | The environment files are never part of the backup |

**Keys are stored apart from the backups.** Keep `APP_KEY`, `APP_PREVIOUS_KEYS` and `RESTIC_PASSWORD` in a password manager of the owner, never in the bucket, its account, or git. A backup is only useful together with them.

**How long:** all backups of the last two days, then one of each of the last 30 days and of each of the last 6 months (`BACKUP_KEEP_DAILY`, `BACKUP_KEEP_MONTHLY`). Data that ActaZ erased for the LGPD stays in the backups for that long, and up to 30 days more in the soft delete of the bucket.

**When it fails,** `ALERT_EMAIL` gets a message through Resend. A dead server cannot write, so also set `HEARTBEAT_URL` to a monitoring service that complains when no call came for six hours, and let a second one ask `https://<host>/up`. The backup also fails, after it was made, when the disk is 85% full.

**The bucket:** private, in Brazil, in another account or project than the server, with a key that may use only this bucket. The server must be able to delete old backups, so somebody who takes over the server could delete all. Against that, turn on **soft delete for at least 30 days**: the key of the server cannot shorten it or empty it. Deleted backups stay readable for those 30 days, for whoever has the bucket and the password. **Turn off versions:** the same key can delete old versions, so they protect nothing, and they would keep erased personal data without end.

**Pre-deploy dumps** are in `/var/lib/actaz/predeploy`, not encrypted, readable only by root: the last three, at most 30 days. Any other copy taken by hand must be encrypted before it leaves the server, for example with `age`.

### Targets

| Target | Value | Basis |
| --- | --- | --- |
| RPO (maximum data loss) | 4 hours | One backup every four hours. restic sends only what changed. |
| RTO (time to serve again) | 4 hours | New server, `install.sh`, the keys, a deploy, `actaz restore`, and the DNS names. |

### Restore

```sh
sudo actaz backups
sudo actaz restore latest --replace-everything      # or the id of a backup
```

The command replaces the database and the files, runs the migrations, and opens ActaZ after the same checks as a deploy. It refuses when the release on the server is older than the backup. If it is interrupted, visitors keep seeing the maintenance page; run it again, or `sudo actaz recover`. **Messages that waited at the time of the backup are sent again,** even if they were sent since: tell the firms. It deletes nothing: at the end it names the database and the folder with the data from before. Remove them when nobody needs them (`sudo -u postgres dropdb <name>`, `sudo rm -r <folder>`).

**On a new server,** after the old one is lost:

1. `install.sh`, then put the **old** `APP_KEY` (and `APP_PREVIOUS_KEYS`) into `actaz.env`, and the old `RESTIC_PASSWORD` and the bucket into `backup.env`. A new `APP_KEY` cannot read the old data.
2. `sudo actaz deploy` with the release of the backup or a newer one.
3. `sudo actaz backups`, choose the newest one from before the loss, and `sudo actaz restore <id> --replace-everything`. Not `backup-init`: the restore turns on the backups. Until then the new server saves nothing, so it cannot push its empty database into the bucket.
4. `sudo actaz add-host` for every host, and point the DNS names to the new address.

### Restore drill

`actaz drill` runs by itself on the first Sunday of each month and by hand after any change to backups, storage or encryption. Its result goes into [docs/ops/restore-drills.md](ops/restore-drills.md). It checks the store, reads the newest backup into a scratch database, and starts `scripts/restore-drill.sh`: the number of rows in every table is the one from the backup, no migration is pending, one Vault object opens with `APP_KEY` (size and SHA-256), and no row links to a record of another firm. A failed drill sends the same message as a failed backup. When the newest backup is older than the last deploy, the drill makes a new one first.

The same script runs on a developer's computer, against a seeded `actaz_wt_<n>` database, never `actaz`:

```sh
APP_KEY=<key that sealed the source> APP_BIN=./target/debug/app \
  VAULT_DIR=storage/app/private/vault \
  scripts/restore-drill.sh 'postgres://user@host/actaz_wt_<n>?host=/var/run/postgresql' actaz_wt_<n>_restore
```

It refuses the `actaz` database as a target, refuses a target that exists, and drops the target after a pass (`KEEP_TARGET=1` keeps it). The Vault check needs `python3` with the `cryptography` package and at least one uploaded Vault document in the source.

### Change of APP_KEY

1. `sudo actaz backup`.
2. In `actaz.env`, move the old key to `APP_PREVIOUS_KEYS` and set the new `APP_KEY`.
3. `sudo systemctl stop actaz.target`, `sudo actaz run vault:migrate-filing-proofs`, `sudo actaz run sealed:rotate-keys`, `sudo actaz restart`. The first command moves files of filing proofs from before the Vault into it; outside the Vault only the key they were written with opens them, and the rotation does not reach them. The command encrypts everything again and recomputes every blind index, among them `contact_match_keys` and the WhatsApp `phone_hash`. Visitors must not come in before it is done.
   Exit code 0 means that every value is under the new key, or that its loss was accepted (step 4). With exit code 1 the command prints a list with the table, the number of values and the IDs of the records, never the content (the first 200 IDs of a table). It also prints the list when a stage breaks off with an error; then the stages after it did not run, so repair the cause and run the command again. The command can run any number of times. Until exit code 0, the security posture page of every firm shows the rotation as incomplete, with the number of values of the whole installation. The list says what is wrong:

   | The list says | What it means | What to do |
   | --- | --- | --- |
   | `ilegíveis` | Neither `APP_KEY` nor `APP_PREVIOUS_KEYS` opens the value. It stays as it is. | If an even older key wrote it, add that key to `APP_PREVIOUS_KEYS`. If no key is left, see step 4. |
   | `sem formato conhecido` | A case text is under the new key, but it is damaged, so its search index is still the old one. | The pages go on working and say "Texto ilegível" for this case. See step 4. |
   | `índice que outro registro já tem` | A WhatsApp thread is under the new key, but the same person already has a newer thread. The old one stays readable; new messages go to the newer one. | Nothing to repair. Accept it (step 4). |
   | `filing_proof_files`: `arquivos ainda fora do Cofre` | The file of a filing proof is not in the Vault. | Run `vault:migrate-filing-proofs`. It names each proof it cannot move, moves the others and then ends with exit code 1. |

4. A value that is lost for good. Look for the original first: an older key, the client, the court, or a backup together with the key of its time. Such a value does not break a page, a list or a job: the page shows "Texto ilegível: fale com o suporte" in its place, the stored value stays until somebody types another one, and a key found later opens it again. The log names table and ID of such a record once after each start of the program. The page of a proposal whose terms are lost is refused with a message; make a new proposal. Three kinds of value still answer with an error: the secret of the two-factor login (that person cannot log in with a code), the values of an NFS-e, and the inquiries of the marketing website. Accepting the loss does not change that.
   - **Can be typed again on its page:** the CPF or CNPJ and the address of a client (the page "Editar" of the client opens without them, and saving it writes them under the new key); the summary for the client portal; the text of a sealed case ("Editar" of the case: what is typed replaces title, CNJ number, subject, opposing party and description together, so have all five at hand); the token of a WhatsApp connection (until then it counts as not connected, and nothing is sent); the key and the webhook token of the payment provider, the login and the password of a court, the credentials of the Domicílio, the secret of an outgoing webhook and the connection of a calendar or mailbox (until then each counts as not configured, and its page says why); the descriptions of expenses, hours and own entries, as long as the record can still be edited. Typing a new value is final: the old one is gone then.
   - **Can be typed again by a few people only:** the subject and the description of a contact. "Editar triagem" exists only for the supervised member who assists on an opportunity of the contact. For everybody else the page goes on naming the text as unreadable; empty the column as in the next point if that is disturbing.
   - **Comes back by itself:** the process number and the content of a publication and the number of a Domicílio communication, when the source sends the same record again.
   - **Can be emptied, then typed again:** any other value that may be missing. After `sudo actaz backup`, empty that one column of that one record in the database, for example `UPDATE court_credentials SET notes = NULL WHERE id = <id>`. The page no longer names it as unreadable, and the record leaves the list.
   - **Has no repair yet:** any other value that must be there. Only a key or a backup brings it back. Ask a developer before changing such a row.
   - **Cannot be typed again at all:** rows that only grow, such as consents, interactions, openings in the Domicílio, reasons of changed deadlines and the events of LGPD requests and security incidents; and files, because the key of each file is itself a stored value (Vault documents and their versions, receipts, filing proofs).
   - **Accept the loss:** `sudo actaz run sealed:rotate-keys --accept-lost <table>:<id>`, once for each record, with table and ID as the list has them. The option can be repeated in one command. It accepts only what this run has just listed, writes `keys.loss_accepted` with table, ID, kind and number of values into the activity log, and changes nothing in the record. From then on the record does not count for the exit code. A filing proof (`filing_proof_files`) is refused while its file still opens and is unchanged: that one belongs into the Vault. Make sure that the file storage works before you accept such a file, because a file that cannot be reached counts as lost. When the same record loses one more value, it is on the list again. The log knows the record and the number of values, not the content: a value that is typed again after its loss was accepted, and then lost once more in a later change of the key, is not listed. The command always prints how many accepted losses it left out, so compare that number with the last run.
5. Keep the old key in `APP_PREVIOUS_KEYS` and in the password manager until the command has ended with exit code 0 and every backup that needs it has expired: 6 months.

## Older databases

A new server needs none of this. For a database from before December 2026, after the deploy:

- `sudo actaz run contacts:backfill-match-keys` (#174) and `sudo actaz run whatsapp:recompute-phone-hashes` (#228), once. Both can run again without harm. Capture, WhatsApp and the client portal find people only through these values.
- `sudo actaz run contacts:backfill-match-keys` once more after the first deploy with #519, also when it ran before: a mobile number with and without the ninth digit now has one key. Until then, a contact stored without the digit is not found by its phone. A foreign WhatsApp number of 10 or 11 digits that an older release took for a Brazilian one cannot be recognized afterwards: the next message of that person opens a new thread, and staff put the right number, with `+`, in the contact.
- Each existing firm must complete [the website intake](#required-setup-for-website-intake-115).

Migrations that need downtime, such as the consents of #112 and the 2027 tax rules (#473), need no special care: every deploy stops the old release before it migrates.
