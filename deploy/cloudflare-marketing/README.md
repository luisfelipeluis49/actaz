# actaz.com.br on Cloudflare Workers (#383)

The marketing site is exported from the ActaZ app and served by the `actaz-marketing` Worker.
The app itself does not need to be online.

- `scripts/export.mjs` saves each marketing page as SSR HTML in `dist/` and its Inertia page object in `dist/__inertia/`. The page list comes from the app's `sitemap.xml`, so new blog articles are exported without changing the script. It also copies `public/` and writes `src/site.generated.json`, which holds the Inertia version, the page list and the redirects.
- `src/worker.ts` handles requests:
  - Static files come from `dist/`.
  - Requests with `X-Inertia` (client-side navigation and prefetch) get the page JSON. A stale asset version gets a 409, so the client reloads.
  - `www` redirects to the apex; `/planos` and `/recursos` redirect with a 301.
  - It adds security headers.
- `src/contact.ts` validates `POST /contato-comercial` with the same rules as `MarketingContactForm` in `src/http/handlers/marketing/contact.rs`; keep the two in sync.
  - Valid requests are stored in the D1 database `actaz-marketing`, table `marketing_inquiries`.
  - Submissions are limited to 5 per minute per IP, and requests from other origins are rejected.
- Routes: `actaz.com.br/*` and `www.actaz.com.br/*`. The existing proxied DNS records stay as they are.

## Redeploy after site changes

Run these from the repository root. Node must be on `PATH`.

```sh
npm run build:ssr
make dev-build
node bootstrap/ssr/app.js &   # SSR server on :13714

# The app with production marketing settings, on a spare port and an empty database: the site needs no data, and the app
# does not start in production on a database with the demo accounts or with a superuser. Nothing is stored on its disk.
createdb actaz_marketing_export && export DATABASE_URL=postgres://.../actaz_marketing_export
./target/debug/app migrate
DURABLE_FILES_ON_LOCAL_DISK=accepted \
APP_ENV=production APP_DEBUG=false APP_URL=https://actaz.com.br \
ACTAZ_MARKETING_HOST=actaz.com.br ACTAZ_MARKETING_ORIGIN=https://actaz.com.br \
ACTAZ_MARKETING_ALLOW_INDEXING=true INERTIA_SSR=true \
./target/debug/app serve --host 127.0.0.1 --port 18090 &

node deploy/cloudflare-marketing/scripts/export.mjs   # fails if a local URL leaks into the export
cd deploy/cloudflare-marketing
npx wrangler d1 migrations apply actaz-marketing --remote
npx wrangler deploy
```

Set `ACTAZ_GOOGLE_SITE_VERIFICATION` on the export run to emit the Search Console tag.

## Reading demo requests

```sh
cd deploy/cloudflare-marketing
npx wrangler d1 execute actaz-marketing --remote \
  --command "SELECT id, name, email, firm_name, team_size, message, datetime(created_at, 'unixepoch') FROM marketing_inquiries ORDER BY id DESC"
```

## Login

The site has no login link. Each firm signs in on its own instance, at a subdomain of its own domain (`actaz.<firm-domain>`).
