# PDF renderer on Cloudflare Workers (#440)

The `actaz-pdf` Worker turns page source from the ActaZ app into PDF/A-2b files with [`@pdfs/lambda-pdf`](https://github.com/luisfelipeluis49/lambda-pdf). It stores nothing and keeps no logs. [ADR 0088](../../docs/adr/0088-pdf-engine.md) explains why.

- `src/handler.ts` answers `POST /render`. The body is `{ title, html, footer, margin }`, as `src/services/pdf/mod.rs` sends it; keep the two in sync. Every request needs `Authorization: Bearer <PDF_SERVICE_TOKEN>`.
- `scripts/engine.mjs` takes the engine from the package and checks its hash. Wrangler writes it to `build/` before `dev` and `deploy`.
- `tests/pdf-worker.test.mjs` runs the handler with the real engine (`npm run test:js`).

## Deploy

Run from this folder, after `npm ci` in the repository root (it checks the package against `package-lock.json`):

```sh
npx wrangler@4.177.0 deploy
# First time, or to change the token. The app needs the same value, so it goes to a private file first.
(umask 077; openssl rand -hex 32 > ~/pdf-service.token)
npx wrangler@4.177.0 secret put PDF_SERVICE_TOKEN < ~/pdf-service.token
```

Give the app the Worker's address and the same token: see "PDF files" in [docs/deploy.md](../../docs/deploy.md). Without the secret the Worker refuses every request.

Plan: Free. It allows 10 ms of CPU per request and tolerates more only now and then, so with this engine larger or frequent documents answer 503. That is enough for trials and the demo. For production the engine is replaced by blood-pdf ([#467](https://github.com/luisfelipeluis49/actaz/issues/467)).

## Run it locally

```sh
echo 'PDF_SERVICE_TOKEN=local' > .dev.vars
npx wrangler@4.177.0 dev --port 8790
```

Start the app with `PDF_SERVICE_URL=http://127.0.0.1:8790 PDF_SERVICE_TOKEN=local`.

## Upgrade the engine

1. Change the version of `@pdfs/lambda-pdf` in `package.json` and the hash in `scripts/engine.mjs`.
2. Run `npm run test:js`.
3. Draw a long draft and an invoice with more than one page, look at the pages, and check both files with [veraPDF](https://verapdf.org) (flavour 2b).
4. Read the list of limits in `src/services/pdf/mod.rs`: a fixed one can be removed.
