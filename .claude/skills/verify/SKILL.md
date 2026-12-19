---
name: verify
description: Verify an ActaZ change by running the app from a fresh clone with an isolated Postgres DB, seeding demo data, and checking changed routes in a browser (axe plus a failure case).
---

# Verify a change end to end

Use after `bash scripts/check.sh` passes, for any change that touches routes, handlers or UI.

## Rules

- Use an isolated database named `actaz_verify_<n>`. Never use the `actaz` DB.
- Never bind port 8000. Pick a free port (e.g. 18080) via the app's port env var in your `.env`.
- Use fake/demo credentials from `db:seed` only. Never read or print `.env` files you didn't create; build your own from `.env.example`.

## Steps

1. **Build** (Cranelift, no LLVM):
   `make dev-build`
2. **Database**:
   ```
   createdb actaz_verify_1
   export DATABASE_URL="postgres://$USER@localhost/actaz_verify_1?host=/var/run/postgresql"
   ./target/debug/app migrate
   ./target/debug/app db:seed
   ```
   (use `$CARGO_TARGET_DIR/debug/app` if the target dir is custom)
3. **Frontend**: `npm ci` if `node_modules` is missing, then `npm run build`.
4. **Run** on a free port in the background: `./target/debug/app` (check its log for the listening address).
5. **Happy path**: with Playwright, sign in with the seeded demo user and open each changed route. Confirm it renders and the main action works.
6. **Accessibility**: run axe (`@axe-core/playwright`, WCAG 2.1 AA tags) on each changed route. Fix violations you introduced.
7. **Failure case** (required): exercise at least one of
   - invalid input (empty/oversized/malformed fields) and confirm a validation error, not a 500;
   - unauthorized access (logged out, or another firm's id) and confirm redirect to login or a uniform 404, never the data.
8. **Clean up**: stop the app, `dropdb actaz_verify_1`, close the browser.

## Report

State what you ran, the routes checked, the axe result, and the failure case with its observed response. If you could not run something, say so.
