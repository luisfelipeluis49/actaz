use super::{setup, title};
use crate::common::finance::{OLD_KEY, category, member_id};
use app::models::{Contact, LegalCase, User};
use app::services::{contact_merge, crm_retention, finance};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn linked_receivable(
    firm_id: i64,
    admin: &User,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
) -> laravel::Result<Vec<i64>> {
    let revenue = category(firm_id, "honorarios_contratuais").await?;
    title(
        firm_id,
        admin,
        "receber",
        revenue,
        5000,
        "2027-03-01",
        1,
        contact_id,
        legal_case_id,
    )
    .await
}

async fn rent_title(firm_id: i64, admin: &User) -> laravel::Result<Vec<i64>> {
    let rent = category(firm_id, "aluguel").await?;
    title(firm_id, admin, "pagar", rent, 2_500, "2027-04-01", 1, None, None).await
}

#[laravel::test]
async fn title_links_move_on_merge_and_disappear_on_erasure(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let source = create!(Contact::factory(){firm_id:firm.id,name:"Contato de origem"}).await?;
    let target = create!(Contact::factory(){firm_id:firm.id,name:"Contato de destino"}).await?;
    let linked = linked_receivable(firm.id, &admin, Some(source.id), None).await?[0];
    contact_merge::merge(&admin, firm.id, source.id, target.id).await?;
    assert_eq!(
        query!("SELECT contact_id FROM finance_title_links WHERE firm_id={firm.id} AND title_id={linked}")
            .scalar::<i64>()
            .await?,
        Some(target.id)
    );
    let erase = create!(Contact::factory(){firm_id:firm.id,name:"Lead para eliminação"}).await?;
    let retained_case = create!(LegalCase::factory(){firm_id:firm.id,title:"Processo mantido"}).await?;
    let erased = linked_receivable(firm.id, &admin, Some(erase.id), Some(retained_case.id)).await?[0];
    assert!(!crm_retention::request_erasure(firm.id, erase.id, admin.id).await?);
    finance::cancel_title(firm.id, erased, "Contrato encerrado", admin.id).await?;
    assert!(crm_retention::request_erasure(firm.id, erase.id, admin.id).await?);
    assert_eq!(
        query!(
            "SELECT contact_id,legal_case_id FROM finance_title_links WHERE firm_id={firm.id} AND title_id={erased}"
        )
        .select_one_as::<(Option<i64>, Option<i64>)>()
        .await?,
        Some((None, Some(retained_case.id)))
    );
    Ok(())
}

async fn create_formula_title(firm_id: i64, admin: &User) -> laravel::Result<()> {
    let admin_id = admin.id;
    finance::create_titles(
        firm_id,
        finance::NewTitle {
            kind: "pagar",
            category_id: category(firm_id, "aluguel").await?,
            default_account_id: None,
            contact_id: None,
            legal_case_id: None,
            description: "=2+2",
            document_number: None,
            issued_on: "2027-01-01",
            due_on: "2027-04-02",
            competence_month: "2027-01-01",
            amount_cents: 100,
            installments: 1,
            created_by: member_id(firm_id, admin_id).await?,
            audit_user_id: admin_id,
        },
    )
    .await?;
    Ok(())
}

#[laravel::test]
async fn activity_metadata_csv_escape_and_encrypted_title_rotation(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let id = rent_title(firm.id, &admin).await?[0];
    let cipher = query!("SELECT description FROM finance_titles WHERE firm_id={firm.id} AND id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(!cipher.contains("Título de teste"));
    assert!(cipher.starts_with("eyJpdiI6"));
    let audit =
        query!("SELECT action,metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.title.created'")
            .select_one_as::<(String, serde_json::Value)>()
            .await?
            .unwrap();
    assert_eq!(audit, ("finance.title.created".to_owned(), json!({"kind":"pagar"})));
    assert_eq!(app::http::handlers::erp::finance::csv_text_cell("=cmd"), "\"'=cmd\"");
    create_formula_title(firm.id, &admin).await?;
    let csv = app
        .get("/erp/financeiro/titulos.csv?kind=pagar")
        .acting_as(&admin)
        .await;
    assert!(csv.text().contains("\"'=2+2\""));
    Ok(())
}

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

async fn write_old_key_ciphertexts(firm_id: i64, id: i64) -> laravel::Result<()> {
    let old_key = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?;
    let old = old_key.encrypt_string("Descrição da chave antiga")?;
    let old_reason = old_key.encrypt_string("Motivo de cancelamento antigo")?;
    laravel::db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.finance_title_description_rotation='on'")
            .statement()
            .await?;
        tx.query(
            "UPDATE finance_titles SET description=$1,cancellation_reason_encrypted=$2 WHERE firm_id=$3 AND id=$4",
        )
        .bind(old)
        .bind(old_reason)
        .bind(firm_id)
        .bind(id)
        .update()
        .await?;
        Ok(())
    })
    .await
}

#[laravel::test(app=app_with_previous_key)]
async fn title_descriptions_rotate_from_previous_app_key(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let id = rent_title(firm.id, &admin).await?[0];
    finance::cancel_title(firm.id, id, "Motivo de cancelamento antigo", admin.id).await?;
    write_old_key_ciphertexts(firm.id, id).await?;
    app.command("sealed:rotate-keys").await.assert_successful();
    let value = query!("SELECT description FROM finance_titles WHERE firm_id={firm.id} AND id={id}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    assert!(!value.uses_previous_key());
    assert_eq!(value.as_str(), "Descrição da chave antiga");
    let reason = query!("SELECT cancellation_reason_encrypted FROM finance_titles WHERE firm_id={firm.id} AND id={id}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    assert!(!reason.uses_previous_key());
    assert_eq!(reason.as_str(), "Motivo de cancelamento antigo");
    Ok(())
}
