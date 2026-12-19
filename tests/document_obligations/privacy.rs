use super::{Fixture, add, fixture};
use app::models::{Firm, LegalCase};
use app::services::document_obligations::{self as ob};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

// --- Confidentiality, tenancy and erasure ---------------------------------------------------------------------------

/// Seeds a foreign firm's obligation, one linked to a sealed case, and one plain obligation of the firm.
async fn seed_visibility_rows(fx: &Fixture) -> laravel::Result<()> {
    let foreign = create!(Firm::factory() {}).await?;
    add(
        foreign.id,
        &fx.admin,
        "Obrigação de outra firma",
        "2027-03-10",
        None,
        None,
    )
    .await?;
    let sealed = create!(LegalCase::factory() {
        firm_id: fx.firm.id,
        title: "Caso sigiloso de visibilidade",
        is_sealed: true,
        strict_seal: true,
        responsible_user_id: Some(fx.autonomo.id),
    })
    .await?;
    add(
        fx.firm.id,
        &fx.admin,
        "Ligada ao caso sigiloso",
        "2027-03-10",
        Some(fx.autonomo.id),
        Some(sealed.id),
    )
    .await?;
    add(fx.firm.id, &fx.admin, "Obrigação da firma", "2027-03-12", None, None).await?;
    Ok(())
}

#[laravel::test]
async fn visibility_is_firm_scoped_and_hides_sealed_case_rows(_: Application) -> laravel::Result<()> {
    let fx = fixture().await?;
    seed_visibility_rows(&fx).await?;

    let seen_by_autonomo: Vec<String> = ob::views_for(&fx.autonomo, fx.firm.id)
        .await?
        .into_iter()
        .map(|v| v.title)
        .collect();
    assert_eq!(seen_by_autonomo, vec!["Obrigação da firma".to_string()]);
    let seen_by_admin: Vec<String> = ob::views_for(&fx.admin, fx.firm.id)
        .await?
        .into_iter()
        .map(|v| v.title)
        .collect();
    assert!(seen_by_admin.contains(&"Ligada ao caso sigiloso".to_string()));
    assert!(!seen_by_admin.contains(&"Obrigação de outra firma".to_string()));
    Ok(())
}

#[laravel::test]
async fn key_rotation_keeps_titles_encrypted_at_rest(_: Application) -> laravel::Result<()> {
    let fx = fixture().await?;
    let id = add(
        fx.firm.id,
        &fx.admin,
        "Título sensível do vencimento",
        "2027-03-10",
        None,
        None,
    )
    .await?;
    let raw = db::query!("SELECT title_encrypted FROM document_obligations WHERE id = {id}")
        .scalar::<String>()
        .await?
        .unwrap_or_default();
    assert!(!raw.contains("Título sensível"), "titles are stored encrypted");
    ob::rotate_encrypted_fields().await?;
    let views = ob::views_for(&fx.admin, fx.firm.id).await?;
    assert!(views.iter().any(|v| v.title == "Título sensível do vencimento"));
    Ok(())
}
