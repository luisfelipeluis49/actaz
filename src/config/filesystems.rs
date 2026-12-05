use laravel::config::filesystems::{Filesystems, LocalDisk};
use laravel::config::{self, Env};

/// Private disk for filing proofs (comprovantes de protocolo, #29, ADR 0015). It has no `.mount()`, so it is never
/// served over HTTP: downloads go through an authorised handler. On Laravel Cloud, attach a private bucket named
/// `filing_proofs`, which replaces this local disk (container disks are wiped on each deploy).
pub const FILING_PROOFS_DISK: &str = "filing_proofs";
/// Dedicated, unmounted private storage for receipt ciphertext. Never follows `FILESYSTEM_DISK`.
pub const CASE_EXPENSE_RECEIPTS_DISK: &str = "case_expense_receipts";

#[config::section]
fn filesystems(env: &Env) -> Filesystems {
    let mut filesystems = Filesystems::from_env(env);

    // A Laravel Cloud bucket with the same name (from `LARAVEL_CLOUD_DISK_CONFIG`) takes precedence...
    if !filesystems.disks.contains_key(FILING_PROOFS_DISK) {
        filesystems.add_disk(FILING_PROOFS_DISK, LocalDisk::new("storage/app/filing-proofs"));
    }
    if !filesystems.disks.contains_key(CASE_EXPENSE_RECEIPTS_DISK) {
        filesystems.add_disk(
            CASE_EXPENSE_RECEIPTS_DISK,
            LocalDisk::new("storage/app/private/case-expense-receipts"),
        );
    }

    filesystems
}
