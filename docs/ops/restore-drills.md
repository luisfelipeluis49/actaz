# Restore drills

Log of backup restore drills (#227). Procedure, targets and the script are in [docs/deploy.md](../deploy.md#backups-and-restore). Run a drill monthly and after any change to backups, storage or encryption. Add a row and, when something went wrong, a note below the table.

| Date | Source | Environment | Dump | Restore | Total | Outcome | Issues found |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-12-10 | Seeded local `actaz_wt_3` (62 migrations, 185 tables, 1 Vault document) | Local PostgreSQL, scratch database `actaz_wt_3_restore` | 9 s | 216 s | 266 s | Passed | See notes |
| 2026-12-25 | Test firm (138 migrations, 212 tables, 1 Vault document), read back from an encrypted backup | Virtual machine with Debian 13 and 2 GB, test bucket on the same machine | – | 1 s | 4 s | Passed | See notes |
| 2026-12-25 | Test firm (140 migrations, 212 tables, 1 Vault document), backup in the real bucket | The production server before its first firm (Debian 13, 2 GB, São Paulo) | 0 s | 5 s | 6 s | Passed | None, see notes |

## 2026-12-10, first local drill

- The source was migrated and seeded with the local app, then one PNG was uploaded through the Vault upload endpoint so the decrypt check had an object. The key was a throwaway `APP_KEY` generated for the drill. No real data or keys were involved.
- All four smoke checks passed: row counts equal in all 185 public tables, no pending migration, the Vault object decrypted with the restored data and the key material (size and SHA-256 matched), and no cross-firm link was found.
- The restore time is inflated. The machine was running several parallel builds (load average above 60), and most of the 216 s went to index creation. Treat it as an upper bound for a database this small, not as a production estimate.
- Issue found and fixed in the script: a non-superuser cannot restore `CREATE EXTENSION` or `COMMENT ON EXTENSION` entries. `vector` comes from `template1`; `pg_trgm` and `unaccent` are now created in the target before the restore, and the dump's extension entries are skipped.
- Not covered: `shellcheck` was not installed on this machine, so the script was only checked with `bash -n`. Done on 2026-12-25: no findings.

## 2026-12-25, first drill of a real backup

- `actaz backup` and `actaz drill` of the [server package](../deploy.md#backups-and-restore), with test data and test keys only. The old mode of the script, which makes its own dump, passed on the same machine too.
- The drill fails, as it must, with another `APP_KEY` and with a damaged file in the bucket. The failure notice was sent to a test server for e-mail.
- Issue found and fixed: the journal filed the lines of the drill under another service, so the reason of a failure was hard to find.
- The same day, power was cut at three moments of a restore (between the two renames of the database, between the two moves of the files, before the migrations) and at two moments of a rollback. ActaZ stayed closed after the restart, the backup refused to run, and the same command, or `actaz recover`, finished the work.
- Not covered: a bucket of a real provider, and a database of real size.

## 2026-12-25, the production server before its first firm

- An invented firm on the real server, with the real `APP_KEY` and the bucket of the real backup. Its administrator accepted the invitation in a browser and uploaded one PDF.
- `actaz drill`: all four checks passed, and the Vault document was decrypted with the right SHA-256.
- Power was cut (a hard reset of the machine) while the server ran: 38 seconds later it answered again, without help.
- Power was cut twice inside `actaz restore latest`, without writing the disk caches first: right after the change was noted, and after the data was loaded but before the migrations. Both times visitors saw the maintenance page, the backup refused to run and sent a failure notice, and `actaz recover` finished the restore. The PDF then had the same SHA-256 as the uploaded file.
- At the end the empty first backup was restored, which removed the invented firm, and the kept copies were deleted.
- Not covered: a database of real size, and a new server built from the backup alone.
