use app::models::{Contact, Firm, LegalCase, User};
use laravel::testing::prelude::*;
use laravel::{db::query, model::create};

mod clients;
mod conflict_records;
mod leads;
mod rules;

async fn seed() -> laravel::Result<i64> {
    Ok(Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?
        .id)
}

async fn member(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn contact(firm_id: i64, status: &str) -> laravel::Result<(i64, i64)> {
    let id = create!(Contact::factory() { firm_id: firm_id, name: "Pessoa de Teste" })
        .await?
        .id;
    query!("UPDATE contacts SET created_at = '2027-03-15 12:00' WHERE firm_id = {firm_id} AND id = {id}")
        .update()
        .await?;
    let opportunity = query!(
        "INSERT INTO opportunities (firm_id, contact_id, title, stage_id, status, created_at, lost_at, won_at, loss_reason)
         SELECT {firm_id}, {id}, 'Atendimento inicial', id, kind, '2027-03-15 12:00+00',
                CASE WHEN kind = 'lost' THEN TIMESTAMPTZ '2027-03-15 12:00+00' END,
                CASE WHEN kind = 'won' THEN TIMESTAMPTZ '2027-03-15 12:00+00' END,
                CASE WHEN kind = 'lost' THEN 'preco' END
         FROM funnel_stages WHERE firm_id = {firm_id} AND kind = {status} ORDER BY position LIMIT 1 RETURNING id"
    ).scalar::<i64>().await?.unwrap();
    Ok((id, opportunity))
}

async fn eligible_closed_client(firm_id: i64) -> laravel::Result<(i64, i64)> {
    let (id, _) = contact(firm_id, "won").await?;
    query!("UPDATE contacts SET contact_type='client',contract_mandate_ended_on='2019-01-01' WHERE firm_id={firm_id} AND id={id}")
        .update().await?;
    let case_id = create!(LegalCase::factory() { firm_id, contact_id: Some(id) })
        .await?
        .id;
    query!("UPDATE legal_cases SET status='closed',opened_on='2010-01-01',closed_on='2019-01-01' WHERE firm_id={firm_id} AND id={case_id}")
        .update().await?;
    Ok((id, case_id))
}

async fn firm_member(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))
}

async fn finance_category(firm_id: i64, code: &str) -> laravel::Result<i64> {
    query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code={code}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

fn erasure_path(id: i64) -> String {
    format!("/erp/crm/contatos/{id}/eliminacao")
}

async fn assert_activity(firm_id: i64, id: i64, action: &str, basis: &str, kept: bool) -> laravel::Result<()> {
    let metadata = query!(
        "SELECT metadata FROM activity_log WHERE firm_id = {firm_id} AND subject_id = {id} AND action = {action}"
    )
    .scalar::<serde_json::Value>()
    .await?;
    assert_eq!(metadata, Some(json!({"basis": basis, "conflict_record_kept": kept})));
    Ok(())
}

const OLD_KEY: &str = "test-only-old-key-for-conflicts!";

fn previous_key_app() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}
