//! Findings stored before #519 were encrypted twice; the migration takes the outer layer off.

use crate::common::encrypted::{plain, text};
use app::models::DocumentValidationResult;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::{crypt, db};

use super::{seed_requirement, setup_fixture, store_case_pdf};

#[path = "../../database/migrations/2026_12_25_005200_unwrap_double_encrypted_validation_results.rs"]
mod migration;

const ISSUES: &str = "[\"Conferência manual\"]";
const SUMMARY: &str = "Validação automática desligada.";

/// Two manual findings, the first with both texts encrypted by hand on top of the column's own encryption.
async fn seed_findings() -> laravel::Result<[i64; 2]> {
    let (firm, admin, _, _, _, contact, legal_case) = setup_fixture(false).await?;
    let (firm_id, case_id) = (firm.id, legal_case.id);
    let document = store_case_pdf(firm_id, case_id, contact.id, admin.id, "Doc").await?;
    let requirement = seed_requirement(firm_id, case_id, contact.id, admin.id, "RG", "rg_cnh", None).await?;
    let twice = (crypt::encrypt_string(ISSUES)?, crypt::encrypt_string(SUMMARY)?);
    let once = (ISSUES.to_owned(), SUMMARY.to_owned());
    let mut stored = [0; 2];
    for (id, (issues, summary)) in stored.iter_mut().zip([twice, once]) {
        *id = create!(DocumentValidationResult {
            firm_id,
            requirement_id: requirement.id,
            vault_document_id: document.id,
            outcome: "manual".to_string(),
            detected_kind: "indeterminado".to_string(),
            legibility: "indeterminado".to_string(),
            holder_name_matches: "indeterminado".to_string(),
            completeness: "indeterminado".to_string(),
            confidence: "indeterminado".to_string(),
            issues_json_encrypted: issues,
            summary_encrypted: Some(summary),
        })
        .await?
        .id;
    }
    Ok(stored)
}

#[laravel::test]
async fn findings_encrypted_twice_become_readable_and_the_others_stay(_app: Application) -> laravel::Result<()> {
    let stored = seed_findings().await?;
    // A second run changes nothing more.
    for _ in 0..2 {
        db::transaction(async |tx| migration::migrate(tx).await).await?;
        for id in stored {
            let row = DocumentValidationResult::find_or_fail(id).await?;
            assert_eq!(text(&row.issues_json_encrypted), ISSUES);
            assert_eq!(plain(&row.summary_encrypted).map(String::as_str), Some(SUMMARY));
        }
    }
    let tampered = db::query!("UPDATE document_validation_results SET outcome = 'ok'")
        .update()
        .await;
    assert!(tampered.is_err(), "the table is append-only again");
    Ok(())
}
