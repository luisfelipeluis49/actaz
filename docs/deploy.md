# Deploying ActaZ on Laravel Cloud

ActaZ compiles to a single Rust binary (`app`) with an optional Node.js Inertia SSR sidecar. Laravel Cloud auto-detects the `laravel-rust` dependency in `Cargo.toml`.

## Build & Runtime Commands

- **Build command:** `npm ci && npm run build && npm run build:ssr && cargo build --release`
- **Web server:** `./target/release/app`
- **Health check route:** `GET /up` (registered in `src/app.rs`)
- **Deploy migration command:** `./target/release/app migrate --force`
- **Seed after migrating:** `./target/release/app db:seed --force`. It's idempotent, and it grants new permissions to the access profiles. Without it, users get 403 on modules that add permissions. See README, "Seeding after migrations".
- **Queue worker command:** `./target/release/app queue:work`
- **Scheduler command:** `./target/release/app schedule:work`

## Required setup for website intake (#115)

**After upgrading, each existing firm must complete ADM → Identificação pública do site before its contact form, booking form, and assistant reopen.** An Administrator must save the responsible lawyer's or society's name, at least one OAB registration with UF, and a public email or phone that receives requests to revoke consent. The public Privacy page lists the configured channels. The migration leaves this setting empty. Verify the published details and all three intake surfaces after saving. See [ADR 0026](adr/0026-public-site-identity-gate.md).

## CRM consent migration

Schedule downtime for the release containing `2026_12_04_000500_create_contact_consents`. Stop the old web server,
workers, and scheduler before running the new binary's migration command. Seed after the migration completes, then
start the new web server, workers, and scheduler. Use a deployment with no rolling overlap. The migration renames
the privacy acknowledgment column and converts existing triage text to ciphertext in place.

## CRM follow-ups job

The release with `2026_12_04_000800_create_follow_ups` adds the hourly `follow_ups.sweep` job (`SweepFollowUps`, [ADR 0024](adr/0024-crm-follow-ups.md)). It needs the scheduler and a queue worker. No flag or secret is needed. The job is idempotent and only updates `follow_ups` rows. It sends nothing to leads. The migration doesn't backfill: only leads created after the deploy get follow-ups.

## Required Laravel Cloud Resources

1. **Database:** Serverless PostgreSQL (`database-postgres` feature enabled in `Cargo.toml`). Future `pgvector` extension for RAG.
2. **Cache:** Valkey / Redis (`redis` feature enabled in `Cargo.toml`; set `CACHE_STORE=redis` in production).
3. **Queue:** Laravel Cloud Managed Queue / SQS (`sqs` feature enabled in `Cargo.toml`; set `QUEUE_CONNECTION=sqs` in production).
4. **Object Storage:** S3-compatible bucket (`FILESYSTEM_DISK=s3`) for GED documents, filing proofs, and firm assets.
5. **Inertia SSR:** Enable the **Inertia SSR** toggle (`INERTIA_SSR=true`) so public website pages render server-side for SEO.
6. **Scheduler:** Enable the **Scheduler** toggle so `schedule:work` runs scheduled jobs (deadline alerts, publication capture, stagnation checks, CRM follow-ups).
7. **Custom Domain:** Attach the firm's institutional domain (e.g., `gammarogoncalves.com.br`) and store its lowercase hostname in `firms.domain`. Public pages and intake return 404 on unmatched hosts in production and staging. The `/up` health check and authenticated ERP use separate routing.

## Production Environment Checklist

- `APP_ENV=production`, `APP_DEBUG=false`, strong `APP_KEY`
- `INERTIA_SSR=true`
- Serve the ERP over HTTPS so Inertia can encrypt its history with Web Crypto.
- `LLM_PROVIDER` and `WHATSAPP_PROVIDER` configured with production secrets in Laravel Cloud environment variables (never in git)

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

**Keys are stored apart from the backups.** Keep `APP_KEY` and `APP_PREVIOUS_KEYS` in the platform's secret store and in an offline copy held by the owner (a password manager or sealed record). Never put them in the same bucket, account or archive as the database dump or the Vault copy, and never in git. After a key rotation (`sealed:rotate-keys`), keep the old key in `APP_PREVIOUS_KEYS` until every backup that needs it has expired.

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

`laravel-rust` 0.3.0 closes a connection that sends no request for **75 seconds** (the `SERVER_IDLE_TIMEOUT` environment variable, in seconds; `0` disables it). Active requests, event streams and WebSocket upgrades stay open. See [ADR 0074](adr/0074-laravel-rust-0-3-0-upgrade.md).

Any proxy or load balancer in front of `serve` must use an **upstream idle timeout (or keep-alive timeout) below 75 seconds**. Otherwise the proxy can reuse a connection the server is already closing and return intermittent 502 errors. Leave `SERVER_IDLE_TIMEOUT` at its default of 75 unless the proxy's value cannot be lowered. In that case raise `SERVER_IDLE_TIMEOUT` above the proxy value.

On Laravel Cloud, check in the environment's networking or load balancer settings (or with Laravel Cloud support) that the upstream keep-alive/idle timeout is below 75 seconds, and that `SERVER_IDLE_TIMEOUT` is not set to a lower value in the environment variables. Laravel Cloud's own timeout is not documented here: **verify it before the first deploy on 0.3.0** and write the confirmed value in this section.
