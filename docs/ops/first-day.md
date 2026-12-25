# The first day with the first firm

One page to tick off. Details are in the [deploy guide](../deploy.md). Allow two hours, and do part 1 some days before.

## 1. Before the day (owner)

- [ ] The server exists ([ADR 0094](../adr/0094-one-server.md)): Debian or Ubuntu, São Paulo, 2 to 4 GB, 20 GB of disk or more, a fixed address, no service account
- [ ] The provider's firewall lets in 80 and 443 (TCP). SSH only from the provider's sign-in tunnel or from your own address
- [ ] A host name for ActaZ points to the server (`APP_URL`), and the firm's domain is ready to be pointed there
- [ ] Resend: account, verified sender domain, API key
- [ ] A private bucket for the backup in another project or at another provider, with **soft delete of at least 30 days and no versions**, and a key for the objects of this bucket only ([commands](../deploy.md#at-google-cloud))
- [ ] The PDF service and its token ([PDF files](../deploy.md#pdf-files-440-467))
- [ ] A person and an e-mail for failure notices, and a monitor for `https://<host>/up` and for the call after each backup
- [ ] Data processing contract with the firm; its name, domain, and the name and e-mail of its administrator

## 2. The server

- [ ] Workflow **Server release** ran on `main`; archive and `.sha256` are on the server
- [ ] `install.sh` finished with "done"
- [ ] `/etc/actaz/actaz.env` and `/etc/actaz/backup.env` are filled in; `sudo actaz check-env` says "ok"
- [ ] **`APP_KEY` and `RESTIC_PASSWORD` are in the owner's password manager, and a second person can reach them**
- [ ] `sudo actaz deploy <archive>` ends with "is in use"
- [ ] `sudo actaz add-host <host of APP_URL>`; `https://<host>/login` opens without a certificate warning
- [ ] `sudo actaz backup-init` (turns on the backup every four hours), `sudo actaz backup`, `sudo actaz drill` all pass
- [ ] `sudo systemctl start actaz-alert@test.service`: the notice arrives
- [ ] `sudo reboot`; after two minutes `sudo actaz status` shows everything active

## 3. The firm

- [ ] The firm's domain points to the server; `sudo actaz add-host <domain> --www`
- [ ] `sudo actaz run firm:create …` ([First firm](../deploy.md#first-firm-486)); the invitation arrives, also not in spam
- [ ] With the administrator: password, second factor, and the invitations of the team
- [ ] Public identity of the website: responsible lawyer, OAB, privacy contact; then the content, then **Site público**
- [ ] One test each: a contact and a case, a deadline, a document in the Vault that opens again, an invoice as PDF
- [ ] The team knows whom to call, and that ActaZ does not replace their own check of deadlines in the first weeks

## 4. The next morning

- [ ] `sudo actaz status`: the last backup says "success"
- [ ] `sudo actaz drill` again, now with the firm's first document: it must not say "NOT CHECKED"; add a row to [restore-drills.md](restore-drills.md)
- [ ] `sudo journalctl -p warning -u 'actaz-*' --since yesterday` shows nothing new
- [ ] The import of publications ran (03:15), if the firm uses it
