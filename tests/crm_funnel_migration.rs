use app::models::{Contact, Firm};
use laravel::testing::prelude::*;
use laravel::{db, model::create};

#[path = "../database/migrations/2026_12_04_000710_link_and_backfill_opportunities.rs"]
mod backfill;

#[laravel::test]
async fn funnel_backfills_only_leads_without_an_opportunity_in_each_firm(app: Application) -> laravel::Result<()> {
    let firm_a = create!(Firm::factory() {}).await?;
    let firm_b = create!(Firm::factory() {}).await?;
    let lead_a =
        create!(Contact::factory() { firm_id: firm_a.id, subject: Some("Sensitive triage text".to_owned()) }).await?;
    let lead_b = create!(Contact::factory() { firm_id: firm_b.id }).await?;
    let client = create!(Contact::factory() { firm_id: firm_b.id, contact_type: "client" }).await?;
    let existing = create!(Contact::factory() { firm_id: firm_b.id }).await?;
    let undated = create!(Contact::factory() { firm_id: firm_a.id }).await?;
    let dated = create!(Contact::factory() { firm_id: firm_a.id }).await?;
    // The framework stores naive timestamps as UTC; a missing creation date must not abort the backfill.
    db::query!("UPDATE contacts SET created_at = NULL WHERE id = {undated.id}")
        .update()
        .await?;
    db::query!("UPDATE contacts SET created_at = '2026-01-01 03:00:00' WHERE id = {dated.id}")
        .update()
        .await?;
    run_backfill(&existing).await?;
    let dated_card = db::query!(
        "SELECT created_at = '2026-01-01T03:00:00Z'::timestamptz FROM opportunities
            WHERE firm_id = {dated.firm_id} AND contact_id = {dated.id}"
    )
    .scalar::<bool>()
    .await?;
    assert_eq!(dated_card, Some(true));
    assert_only_leads_without_a_card_were_backfilled(&app, [lead_a, lead_b, undated], &client, &existing).await;
    Ok(())
}

/// Drops the interaction link column, seeds an existing card for `existing` and runs the migration.
async fn run_backfill(existing: &Contact) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("ALTER TABLE contact_interactions DROP COLUMN opportunity_id")
            .statement()
            .await?;
        tx.query(
            "INSERT INTO opportunities (firm_id, contact_id, stage_id, title)
             SELECT firm_id, $2, id, 'Existing card' FROM funnel_stages WHERE firm_id = $1 AND name = 'Novo'",
        )
        .bind(existing.firm_id)
        .bind(existing.id)
        .statement()
        .await?;
        backfill::migrate(tx).await
    })
    .await
}

async fn assert_only_leads_without_a_card_were_backfilled(
    app: &Application,
    leads: [Contact; 3],
    client: &Contact,
    existing: &Contact,
) {
    for lead in leads {
        app.assert_database_has(
            "opportunities",
            json!({"firm_id": lead.firm_id, "contact_id": lead.id, "title": "Atendimento inicial", "status": "open"}),
        )
        .await;
    }
    app.assert_database_missing(
        "opportunities",
        json!({"firm_id": client.firm_id, "contact_id": client.id}),
    )
    .await;
    app.assert_database_missing(
        "opportunities",
        json!({"firm_id": existing.firm_id, "contact_id": existing.id, "title": "Atendimento inicial"}),
    )
    .await;
}
