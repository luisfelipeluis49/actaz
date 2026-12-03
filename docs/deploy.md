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

## Required Laravel Cloud Resources

1. **Database:** Serverless PostgreSQL (`database-postgres` feature enabled in `Cargo.toml`). Future `pgvector` extension for RAG.
2. **Cache:** Valkey / Redis (`redis` feature enabled in `Cargo.toml`; set `CACHE_STORE=redis` in production).
3. **Queue:** Laravel Cloud Managed Queue / SQS (`sqs` feature enabled in `Cargo.toml`; set `QUEUE_CONNECTION=sqs` in production).
4. **Object Storage:** S3-compatible bucket (`FILESYSTEM_DISK=s3`) for GED documents, filing proofs, and firm assets.
5. **Inertia SSR:** Enable the **Inertia SSR** toggle (`INERTIA_SSR=true`) so public website pages render server-side for SEO.
6. **Scheduler:** Enable the **Scheduler** toggle so `schedule:work` runs scheduled jobs (deadline alerts, publication capture, stagnation checks).
7. **Custom Domain:** Attach the firm's institutional domain (e.g., `gammarogoncalves.com.br`) and configure `firms.domain` so multi-tenant host resolution routes public traffic to the firm's site.

## Production Environment Checklist

- `APP_ENV=production`, `APP_DEBUG=false`, strong `APP_KEY`
- `INERTIA_SSR=true`
- `LLM_PROVIDER` and `WHATSAPP_PROVIDER` configured with production secrets in Laravel Cloud environment variables (never in git)
