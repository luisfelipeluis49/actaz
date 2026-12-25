# ADR 0094: ActaZ Runs on One Plain Linux Server

- **Status:** Accepted. The owner approved one small server at Google Cloud in São Paulo on 2026-12-25.
- **Date:** 2026-12-25
- **Related:** [ADR 0047](0047-vault.md) (Vault), [ADR 0076](0076-database-role-least-privilege.md) (database role), [ADR 0088](0088-pdf-engine.md) (PDF service), [ADR 0090](0090-first-production-start.md) (start checks), [deploy guide](../deploy.md)
- **Replaces:** Laravel Cloud as the place of production, in ADR 0002, 0009, 0015, 0047 and 0059

## Context

The first firms start in January 2027. The owner wants Google Cloud in São Paulo and low cost. A few firms produce little
traffic, so managed databases, load balancers and queues would cost more than the server itself. The package must not
depend on a provider, so that a move stays easy.

## Decision

### 1. One server for everything

The web server, the queue worker, the scheduler, PostgreSQL 18 with pgvector and Caddy run on one Debian or Ubuntu server
with 2 to 4 GB of memory. Only the PDF service stays outside. Queue, cache and sessions live in PostgreSQL, so Redis is
not needed. systemd limits the memory of each process and starts it again. We use no containers: they would bring a second
system to update and make the memory limits harder to see.

### 2. The files are on the disk of the server

`DURABLE_FILES_ON_LOCAL_DISK=accepted`. One disk and one backup keep the database and the files of the same moment
together. Object storage stays possible for each disk and has to be backed up separately.

### 3. No password for the database

PostgreSQL listens only on its Unix socket. The system user `actaz` is the role `actaz`, without special rights. The
extension `vector` needs a superuser, so `install.sh` creates it and a restore creates it again. The database uses the ICU
locale `pt-BR`, so names with accents are sorted correctly.

### 4. A failed deploy puts back the database

Migrations only go forward and may drop columns that the old program reads (#473). So the deploy stops ActaZ, saves the
database, migrates, starts the web server, and checks it while visitors see a maintenance page. When a check fails,
database and program go back together, and nothing is lost, because no visitor could write. The price is about a minute of
downtime for each deploy. A rollback after visitors have worked would lose their data when there were migrations; it
needs `--lose-data`.

The worker starts only after the release is accepted, and nothing is put back after that: an older database would send
messages again. One state file marks an unfinished deploy, rollback or restore. The same file closes the site, keeps the
worker off, and stops the backup, so a power cut cannot open half of a restore or save it as the newest backup.

### 5. Releases come from GitHub Actions, by hand

The workflow *Server release* builds one archive from a commit of `main`, on Ubuntu 22.04, whose C library is older than
those we support. The archive also holds the official Node.js and an SSR bundle that needs no `node_modules`. A person
downloads it and copies it to the server. So GitHub has no key of the server, and the server has none of GitHub.

### 6. Caddy with a list of hosts

`actaz add-host` adds a name, and Caddy gets the certificate. We did not choose certificates on demand: Caddy would have
to ask ActaZ whether a host belongs to a firm, and that address does not exist yet. Caddy comes from its own repository,
because the version of the distributions is from 2022.

### 7. restic for the backup

One dump and all files go into one encrypted store in an S3-compatible bucket, every four hours. All backups of two days
stay, then one a day for 30 days and one a month for 6 months. restic sends only what changed, so many files do not cost
a full copy each time. Its password is on the server, which holds the open data anyway, and never in the bucket. The
monthly drill restores the newest backup with the real `APP_KEY`.

### 8. An environment check before every start

`check-env.sh` runs before each process. It is stricter than ActaZ itself, which also has to allow other platforms: for
example, it refuses the cache in memory and the log mailer.

## Consequences

- The server is a single point of failure. When it is lost, up to 4 hours of data are lost, and a new server takes up to
  4 hours. A daily snapshot of the disk at the provider is cheap and shortens both.
- Somebody has to look after it: read the failure notices, deploy, and install a new Debian or Ubuntu every few years.
- The web server and the worker share two processors. A long import makes pages slower. The next step is a larger server;
  the one after that, a second server for PostgreSQL. `DATABASE_URL` allows it.
- A person who takes over the server has the keys and the data of all firms. ADR 0076 limits the database role, and
  systemd limits the processes, but one server is one level of trust.

## The server at Google Cloud

- **Server:** São Paulo (`southamerica-east1`), 2 virtual processors and 2 GB of memory, Debian 13, 30 GB of disk. The next
  step is 4 GB, which needs only a restart.
- **Access:** no SSH port is open to the internet. A person signs in at Google first and reaches the server through its
  tunnel (IAP); ports 80 and 443 are open for everybody.
  The server has no service account, so whoever takes it over does not reach the project.
- **Backup:** a private bucket in São Paulo. Its key may use only the objects of this bucket and cannot change its
  settings. Deleted objects stay recoverable for 30 days (soft delete), even when somebody takes over the server and
  deletes them. Versions stay off: the key could delete them, and they would keep erased personal data without end.
- **Cost:** a budget with notices by e-mail at 50, 85 and 100% of the monthly limit.
