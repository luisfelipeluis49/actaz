# Restore drills

Log of backup restore drills (#227). Procedure, targets and the script are in [docs/deploy.md](../deploy.md#backups-and-restore). Run a drill monthly and after any change to backups, storage or encryption. Add a row and, when something went wrong, a note below the table.

| Date | Source | Environment | Dump | Restore | Total | Outcome | Issues found |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-12-10 | Seeded local `actaz_wt_3` (62 migrations, 185 tables, 1 Vault document) | Local PostgreSQL, scratch database `actaz_wt_3_restore` | 9 s | 216 s | 266 s | Passed | See notes |

## 2026-12-10, first local drill

- The source was migrated and seeded with the local app, then one PNG was uploaded through the Vault upload endpoint so the decrypt check had an object. The key was a throwaway `APP_KEY` generated for the drill. No real data or keys were involved.
- All four smoke checks passed: row counts equal in all 185 public tables, no pending migration, the Vault object decrypted with the restored data and the key material (size and SHA-256 matched), and no cross-firm link was found.
- The restore time is inflated. The machine was running several parallel builds (load average above 60), and most of the 216 s went to index creation. Treat it as an upper bound for a database this small, not as a production estimate.
- Issue found and fixed in the script: a non-superuser cannot restore `CREATE EXTENSION` or `COMMENT ON EXTENSION` entries. `vector` comes from `template1`; `pg_trgm` and `unaccent` are now created in the target before the restore, and the dump's extension entries are skipped.
- Not covered: `shellcheck` was not installed on this machine, so the script was only checked with `bash -n`. Run `shellcheck scripts/restore-drill.sh` where it is available.
