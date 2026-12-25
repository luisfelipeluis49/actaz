use std::collections::HashSet;
use std::time::{Duration, SystemTime};

use laravel::console::{Console, command};
use laravel::db;
use laravel::storage;
use laravel::stream::TryStreamExt;

use crate::config::filesystems::VAULT_DISK;
pub use crate::services::filing_proofs::migration::migrate_one;

/// Idempotently move existing filing-proof objects into encrypted Vault storage. A proof that cannot be moved keeps its
/// old file, is named, and does not hold back the others; the command then ends with exit code 1.
#[command("vault:migrate-filing-proofs")]
pub async fn migrate_filing_proofs(console: &mut Console) -> laravel::Result<u8> {
    let proofs = db::query!("SELECT firm_id,id FROM filing_proofs WHERE erased_at IS NULL ORDER BY firm_id,id")
        .select_as::<(i64, i64)>()
        .await?;
    let mut moved = 0;
    let mut already_moved = 0;
    let mut failed = 0;
    for (firm_id, proof_id) in proofs {
        match migrate_one(firm_id, proof_id).await {
            Ok(true) => moved += 1,
            Ok(false) => already_moved += 1,
            Err(error) => {
                failed += 1;
                console.error(format!(
                    "Comprovante {proof_id} do escritório {firm_id} não foi movido: {error}"
                ));
            }
        }
    }
    console.success(format!(
        "{moved} comprovantes movidos; {already_moved} já estavam no Cofre; {failed} não foram movidos."
    ));
    Ok(u8::from(failed > 0))
}

/// Removes old encrypted objects left behind when a process failed between object write and database commit.
#[command("vault:sweep-orphans")]
pub async fn sweep_orphans(console: &mut Console) -> laravel::Result<()> {
    let disk = storage::disk(VAULT_DISK)?;
    let referenced = db::query!(
        "SELECT storage_path FROM vault_documents WHERE disk={VAULT_DISK}
         UNION
         SELECT storage_path FROM vault_document_versions WHERE disk={VAULT_DISK}"
    )
    .select_as::<String>()
    .await?
    .into_iter()
    .collect::<HashSet<_>>();
    let cutoff = SystemTime::now() - Duration::from_secs(24 * 60 * 60);
    let mut objects = disk.all_files("firms");
    let mut removed = 0;
    while let Some(path) = objects.try_next().await? {
        if !path.ends_with(".v1.enc") || referenced.contains(&path) {
            continue;
        }
        if disk
            .metadata(&path)
            .await?
            .last_modified
            .is_some_and(|modified| modified < cutoff)
        {
            disk.delete(&path).await?;
            removed += 1;
        }
    }
    console.success(format!("{removed} arquivos órfãos do Cofre removidos."));
    Ok(())
}
