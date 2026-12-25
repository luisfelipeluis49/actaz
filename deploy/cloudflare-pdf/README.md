# PDF renderer on Cloudflare Workers (#440, #467)

The `actaz-pdf` Worker turns page source from the ActaZ app into tagged PDF/A-2b files with [`@pdfs/blood-pdf`](https://github.com/luisfelipeluis49/blood-pdf). It stores nothing and keeps no logs. [ADR 0088](../../docs/adr/0088-pdf-engine.md) explains why.

- `src/handler.ts` answers `POST /render`. The body is `{ title, html, footer, margin }`, as `src/services/pdf/mod.rs` sends it; keep the two in sync. Every request needs `Authorization: Bearer <PDF_SERVICE_TOKEN>`.
- `src/worker.ts` adds the font: the regular and bold serif of `@pdfs/blood-pdf-fonts` (Liberation Serif, [OFL 1.1](OFL.txt)). The app keeps only characters these have, see `DRAWABLE` in `src/services/pdf/html.rs`.
- `tests/pdf-worker.test.mjs` runs the handler with the real engine (`npm run test:js`).

The Worker uploads about 0.31 MB gzipped (the Free plan allows 3 MB).

## Deploy

Run from this folder, after `npm ci` in the repository root:

```sh
npx wrangler@4.177.0 deploy
# First time, or to change the token. The app needs the same value, so it goes to a private file first.
(umask 077; openssl rand -hex 32 > ~/pdf-service.token)
npx wrangler@4.177.0 secret put PDF_SERVICE_TOKEN < ~/pdf-service.token
```

Give the app the Worker's address and the same token: see "PDF files" in [docs/deploy.md](../../docs/deploy.md). Without the secret the Worker refuses every request.

**Order, when the app changes what it sends: deploy the Worker first, then the app.** For the change to blood-pdf (#467): the new app sends characters and table headers that the old Worker would draw wrongly. The new Worker draws an old app's pages, with a 2 mm narrower text column until the app follows.

Plan: Free. It allows 10 ms of CPU per request and tolerates more only now and then. Drafts and invoices of a few pages stay under it; long documents do not (ADR 0088 section 9).

## Run it locally

```sh
echo 'PDF_SERVICE_TOKEN=local' > .dev.vars
npx wrangler@4.177.0 dev --local --port 8790
```

Start the app with `PDF_SERVICE_URL=http://127.0.0.1:8790 PDF_SERVICE_TOKEN=local`.

## Upgrade the engine or the fonts

1. Change the exact version in `package.json` and run `npm install`.
2. Run `npm run test:js`. With new fonts, bring `DRAWABLE` in `src/services/pdf/html.rs` in step with them; a test compares the two.
3. Draw a long draft, an invoice with more than one page and a note, look at the pages, and check the files with [veraPDF](https://verapdf.org) (flavour 2b).
4. Read the notes on markup in `src/services/pdf/mod.rs`: one for a fixed limit can be removed.
