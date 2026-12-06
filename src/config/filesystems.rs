use laravel::config::filesystems::{Filesystems, LocalDisk, S3Disk};
use laravel::config::{self, Env};

/// Private disk for filing proofs (comprovantes de protocolo, #29, ADR 0015). It has no `.mount()`, so it is never
/// served over HTTP: downloads go through an authorised handler. On Laravel Cloud, attach a private bucket named
/// `filing_proofs`, which replaces this local disk (container disks are wiped on each deploy).
pub const FILING_PROOFS_DISK: &str = "filing_proofs";
/// Dedicated, unmounted private storage for receipt ciphertext. Never follows `FILESYSTEM_DISK`.
pub const CASE_EXPENSE_RECEIPTS_DISK: &str = "case_expense_receipts";
/// Dedicated unmounted disk for encrypted Vault objects.
pub const VAULT_DISK: &str = "vault";
/// Dedicated public-asset disk for firm website logos and favicons (#63, ADR 0059), separate from Vault.
pub const PUBLIC_SITE_ASSETS_DISK: &str = "public_site_assets";

#[config::section]
fn filesystems(env: &Env) -> Filesystems {
    let mut filesystems = Filesystems::from_env(env);

    // A Laravel Cloud bucket with the same name (from `LARAVEL_CLOUD_DISK_CONFIG`) takes precedence...
    if !filesystems.disks.contains_key(FILING_PROOFS_DISK) {
        if !filesystems.disks.contains_key(PUBLIC_SITE_ASSETS_DISK) {
            filesystems.add_disk(
                PUBLIC_SITE_ASSETS_DISK,
                LocalDisk::new("storage/app/public/site-assets"),
            );
        }

        filesystems.add_disk(FILING_PROOFS_DISK, LocalDisk::new("storage/app/filing-proofs"));
    }
    if !filesystems.disks.contains_key(CASE_EXPENSE_RECEIPTS_DISK) {
        if !filesystems.disks.contains_key(PUBLIC_SITE_ASSETS_DISK) {
            filesystems.add_disk(
                PUBLIC_SITE_ASSETS_DISK,
                LocalDisk::new("storage/app/public/site-assets"),
            );
        }

        filesystems.add_disk(
            CASE_EXPENSE_RECEIPTS_DISK,
            LocalDisk::new("storage/app/private/case-expense-receipts"),
        );
    }
    if !filesystems.disks.contains_key(VAULT_DISK) {
        if env.get::<String>("VAULT_STORAGE_DRIVER").as_deref() == Some("s3") {
            let bucket = env.get::<String>("VAULT_S3_BUCKET").unwrap_or_default();
            let region = env.get::<String>("AWS_DEFAULT_REGION").unwrap_or_default();
            let mut disk = S3Disk::new(bucket, region);
            if let (Some(key), Some(secret)) = (
                env.get::<String>("AWS_ACCESS_KEY_ID"),
                env.get::<String>("AWS_SECRET_ACCESS_KEY"),
            ) {
                disk = disk.credentials(key, secret);
            }
            if let Some(endpoint) = env.get::<String>("AWS_ENDPOINT") {
                disk = disk.endpoint(endpoint);
            }
            if env.get::<bool>("AWS_USE_PATH_STYLE_ENDPOINT").unwrap_or(false) {
                disk = disk.path_style();
            }
            if !filesystems.disks.contains_key(PUBLIC_SITE_ASSETS_DISK) {
                filesystems.add_disk(
                    PUBLIC_SITE_ASSETS_DISK,
                    LocalDisk::new("storage/app/public/site-assets"),
                );
            }

            filesystems.add_disk(VAULT_DISK, disk);
        } else {
            if !filesystems.disks.contains_key(PUBLIC_SITE_ASSETS_DISK) {
                filesystems.add_disk(
                    PUBLIC_SITE_ASSETS_DISK,
                    LocalDisk::new("storage/app/public/site-assets"),
                );
            }

            filesystems.add_disk(VAULT_DISK, LocalDisk::new("storage/app/private/vault"));
        }
    }

    if !filesystems.disks.contains_key(PUBLIC_SITE_ASSETS_DISK) {
        filesystems.add_disk(
            PUBLIC_SITE_ASSETS_DISK,
            LocalDisk::new("storage/app/public/site-assets"),
        );
    }

    filesystems
}
