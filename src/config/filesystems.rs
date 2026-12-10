use laravel::config::filesystems::{DiskConfig, Filesystems, LocalDisk, S3Disk};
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

    // A Laravel Cloud bucket with the same name (from `LARAVEL_CLOUD_DISK_CONFIG`) takes precedence in both helpers below.
    add_local_disks(&mut filesystems);
    for disk in DURABLE_DISKS {
        add_durable_disk(&mut filesystems, env, disk);
    }

    filesystems
}

/// Adds the local-only private disks unless a Laravel Cloud bucket with the same name already exists.
fn add_local_disks(filesystems: &mut Filesystems) {
    let locals = [
        (FILING_PROOFS_DISK, "storage/app/filing-proofs"),
        (CASE_EXPENSE_RECEIPTS_DISK, "storage/app/private/case-expense-receipts"),
    ];
    for (name, root) in locals {
        if !filesystems.disks.contains_key(name) {
            filesystems.add_disk(name, LocalDisk::new(root));
        }
    }
}

/// The Vault (ADR 0047) and public site assets (ADR 0059) disks, each local by default and S3 on request.
const DURABLE_DISKS: [DurableDisk; 2] = [
    DurableDisk {
        name: VAULT_DISK,
        driver_var: "VAULT_STORAGE_DRIVER",
        bucket_var: "VAULT_S3_BUCKET",
        local_root: "storage/app/private/vault",
    },
    DurableDisk {
        name: PUBLIC_SITE_ASSETS_DISK,
        driver_var: "PUBLIC_SITE_ASSETS_STORAGE_DRIVER",
        bucket_var: "PUBLIC_SITE_ASSETS_S3_BUCKET",
        local_root: "storage/app/public/site-assets",
    },
];

/// A disk that is local by default and S3 when `driver_var` is `s3` (ADR 0047, ADR 0059).
#[derive(Clone, Copy)]
struct DurableDisk {
    name: &'static str,
    driver_var: &'static str,
    bucket_var: &'static str,
    local_root: &'static str,
}

/// Adds the disk unless a Laravel Cloud bucket with the same name already exists.
fn add_durable_disk(filesystems: &mut Filesystems, env: &Env, disk: DurableDisk) {
    if filesystems.disks.contains_key(disk.name) {
        return;
    }
    if env.get::<String>(disk.driver_var).as_deref() == Some("s3") {
        filesystems.add_disk(disk.name, s3_disk_from_env(env, disk.bucket_var));
    } else {
        filesystems.add_disk(disk.name, LocalDisk::new(disk.local_root));
    }
}

/// Builds an S3 disk from the shared AWS variables and the bucket named by `bucket_var`.
fn s3_disk_from_env(env: &Env, bucket_var: &str) -> S3Disk {
    let bucket = env.get::<String>(bucket_var).unwrap_or_default();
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
    disk
}

/// Names of the durable disks (Vault, public site assets) that resolve to a container-local disk. The caller
/// decides whether that matters (it does only in production).
pub fn ephemeral_durable_disks(filesystems: &Filesystems) -> Vec<&'static str> {
    DURABLE_DISKS
        .into_iter()
        .map(|disk| disk.name)
        .filter(|name| matches!(filesystems.disks.get(*name), Some(DiskConfig::Local(_))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> Env {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn assets_s3_env() -> Env {
        env(&[
            ("PUBLIC_SITE_ASSETS_STORAGE_DRIVER", "s3"),
            ("PUBLIC_SITE_ASSETS_S3_BUCKET", "assets-bucket"),
            ("AWS_DEFAULT_REGION", "sa-east-1"),
        ])
    }

    #[test]
    fn site_assets_default_to_local_disk() {
        let fs = filesystems(&env(&[]));
        assert!(matches!(fs.disks[PUBLIC_SITE_ASSETS_DISK], DiskConfig::Local(_)));
        let other_driver = filesystems(&env(&[("PUBLIC_SITE_ASSETS_STORAGE_DRIVER", "local")]));
        assert!(matches!(
            other_driver.disks[PUBLIC_SITE_ASSETS_DISK],
            DiskConfig::Local(_)
        ));
    }

    #[test]
    fn site_assets_use_s3_when_driver_is_s3() {
        let fs = filesystems(&assets_s3_env());
        assert!(matches!(fs.disks[PUBLIC_SITE_ASSETS_DISK], DiskConfig::S3(_)));
        assert!(matches!(fs.disks[VAULT_DISK], DiskConfig::Local(_)));
    }

    #[test]
    fn vault_uses_s3_when_driver_is_s3() {
        let fs = filesystems(&env(&[
            ("VAULT_STORAGE_DRIVER", "s3"),
            ("VAULT_S3_BUCKET", "vault-bucket"),
        ]));
        assert!(matches!(fs.disks[VAULT_DISK], DiskConfig::S3(_)));
        assert!(matches!(fs.disks[PUBLIC_SITE_ASSETS_DISK], DiskConfig::Local(_)));
    }

    fn site_assets_disk() -> DurableDisk {
        DURABLE_DISKS
            .into_iter()
            .find(|disk| disk.name == PUBLIC_SITE_ASSETS_DISK)
            .expect("site assets disk is declared")
    }

    #[test]
    fn laravel_cloud_bucket_wins_over_variables() {
        let mut fs = Filesystems::default();
        fs.add_disk(PUBLIC_SITE_ASSETS_DISK, S3Disk::new("cloud-bucket", "sa-east-1"));
        add_durable_disk(&mut fs, &assets_s3_env(), site_assets_disk());
        let DiskConfig::S3(disk) = &fs.disks[PUBLIC_SITE_ASSETS_DISK] else {
            panic!("expected the pre-existing S3 disk to stay");
        };
        assert_eq!(disk.bucket, "cloud-bucket");
    }

    #[test]
    fn warning_lists_local_durable_disks() {
        let fs = filesystems(&env(&[]));
        assert_eq!(ephemeral_durable_disks(&fs), vec![VAULT_DISK, PUBLIC_SITE_ASSETS_DISK]);
    }

    #[test]
    fn warning_is_empty_for_s3_disks() {
        let s3 = filesystems(&env(&[
            ("VAULT_STORAGE_DRIVER", "s3"),
            ("VAULT_S3_BUCKET", "v"),
            ("PUBLIC_SITE_ASSETS_STORAGE_DRIVER", "s3"),
            ("PUBLIC_SITE_ASSETS_S3_BUCKET", "a"),
        ]));
        assert!(ephemeral_durable_disks(&s3).is_empty());
    }

    #[test]
    fn warning_reports_only_the_local_disk_when_vault_is_a_cloud_bucket() {
        let mut fs = Filesystems::default();
        fs.add_disk(VAULT_DISK, S3Disk::new("cloud-vault", "sa-east-1"));
        for disk in DURABLE_DISKS {
            add_durable_disk(&mut fs, &env(&[]), disk);
        }
        assert_eq!(ephemeral_durable_disks(&fs), vec![PUBLIC_SITE_ASSETS_DISK]);
    }
}
