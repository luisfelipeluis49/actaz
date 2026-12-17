use crate::common::members::membership_id;
use app::models::legal_case::LegalCase;
use app::models::sealed_case_view::SURFACE_TIMESHEET;
use app::models::{Contact, Firm};
use app::services::{invoicing, timesheets};
use laravel::db;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{DAY, create_http_entry, direct_entry, set_rate, setup};

#[laravel::test]
async fn entry_mutations_require_visibility_to_current_and_destination_cases(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    let membership = membership_id(f.firm.id, f.collaborator.id).await?;
    let mut hidden_for_author = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        responsible_user_id: None,
    })
    .await?;
    hidden_for_author.seal(f.autonomous.id).await?;
    let mut hidden_for_approver = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        responsible_user_id: None,
    })
    .await?;
    hidden_for_approver.seal(f.collaborator.id).await?;

    let edit_id = direct_entry(
        f.firm.id,
        membership,
        hidden_for_author.id,
        DAY,
        20,
        "entry hidden from author",
        "rascunho",
        None,
        None,
    )
    .await?;
    let delete_id = direct_entry(
        f.firm.id,
        membership,
        hidden_for_author.id,
        DAY,
        20,
        "entry hidden from author",
        "rascunho",
        None,
        None,
    )
    .await?;
    let submit_id = direct_entry(
        f.firm.id,
        membership,
        hidden_for_author.id,
        DAY,
        20,
        "entry hidden from author",
        "rascunho",
        None,
        None,
    )
    .await?;
    let reopen_id = direct_entry(
        f.firm.id,
        membership,
        hidden_for_author.id,
        DAY,
        20,
        "entry hidden from author",
        "aprovado",
        Some(25_000),
        Some("associado_pleno"),
    )
    .await?;
    let approve_id = direct_entry(
        f.firm.id,
        membership,
        hidden_for_approver.id,
        DAY,
        20,
        "entry hidden from approver",
        "enviado",
        None,
        None,
    )
    .await?;
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "20")
        .await
        .assert_redirect();
    let destination_id = query!("SELECT id FROM time_entries WHERE firm_id = {f.firm.id} AND legal_case_id = {f.legal_case.id} ORDER BY id DESC LIMIT 1")
        .scalar::<i64>()
        .await?
        .unwrap();

    query!(
        "DELETE FROM profile_permission WHERE profile_id = (SELECT id FROM profiles WHERE name = 'Administrator')
        AND permission_id = (SELECT id FROM permissions WHERE key = 'law.cases.all.view')"
    )
    .delete()
    .await?;

    app.put(format!("/erp/horas/{edit_id}"))
        .acting_as(&f.collaborator)
        .json(json!({"worked_on":DAY,"duration":"25","description":"Mudança"}))
        .await
        .assert_status(404);
    app.delete(format!("/erp/horas/{delete_id}"))
        .acting_as(&f.collaborator)
        .await
        .assert_status(404);
    app.post(format!("/erp/horas/{submit_id}/enviar"))
        .acting_as(&f.collaborator)
        .await
        .assert_status(404);
    app.post(format!("/erp/horas/{approve_id}/aprovacao"))
        .acting_as(&f.autonomous)
        .await
        .assert_status(404);
    app.post(format!("/erp/horas/{reopen_id}/reabrir"))
        .acting_as(&f.admin)
        .await
        .assert_status(404);
    app.put(format!("/erp/horas/{destination_id}"))
        .acting_as(&f.collaborator)
        .json(json!({
            "legal_case_id":hidden_for_author.id,
            "worked_on":DAY,
            "duration":"25",
            "description":"Destino não visível",
            "billable":true
        }))
        .await
        .assert_status(404);
    Ok(())
}

#[laravel::test]
async fn only_author_edits_or_deletes_draft_and_sent_entries_and_approval_is_scoped(
    app: Application,
) -> laravel::Result<()> {
    let f = setup().await?;
    set_rate(f.firm.id, f.collaborator.id, 25_000).await?;
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "30")
        .await
        .assert_redirect();
    let id = query!("SELECT id FROM time_entries WHERE firm_id = {f.firm.id} ORDER BY id DESC LIMIT 1")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.put(format!("/erp/horas/{id}"))
        .acting_as(&f.autonomous)
        .json(json!({"worked_on":DAY,"duration":"20","description":"Outra atividade"}))
        .await
        .assert_status(403);
    app.put(format!("/erp/horas/{id}"))
        .acting_as(&f.collaborator)
        .json(json!({"worked_on":DAY,"duration":"25","description":"Atividade ajustada"}))
        .await
        .assert_redirect();
    app.delete(format!("/erp/horas/{id}"))
        .acting_as(&f.autonomous)
        .await
        .assert_status(403);
    app.delete(format!("/erp/horas/{id}"))
        .acting_as(&f.collaborator)
        .await
        .assert_redirect();
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "30")
        .await
        .assert_redirect();
    let id = query!("SELECT id FROM time_entries WHERE firm_id = {f.firm.id} ORDER BY id DESC LIMIT 1")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.post(format!("/erp/horas/{id}/enviar"))
        .acting_as(&f.collaborator)
        .await
        .assert_redirect();
    app.put(format!("/erp/horas/{id}"))
        .acting_as(&f.collaborator)
        .json(json!({"worked_on":DAY,"duration":"20","description":"Atividade enviada ajustada"}))
        .await
        .assert_redirect();
    app.post(format!("/erp/horas/{id}/aprovacao"))
        .acting_as(&f.collaborator)
        .await
        .assert_status(403);
    app.post(format!("/erp/horas/{id}/aprovacao"))
        .acting_as(&f.autonomous)
        .await
        .assert_redirect();
    app.delete(format!("/erp/horas/{id}"))
        .acting_as(&f.collaborator)
        .await
        .assert_status(403);
    Ok(())
}

#[laravel::test]
async fn faturado_rows_reject_sql_update_and_delete(_: Application) -> laravel::Result<()> {
    let f = setup().await?;
    let client = create!(Contact::factory() { firm_id: f.firm.id, contact_type: "client", status: "active" }).await?;
    query!("UPDATE legal_cases SET contact_id={client.id} WHERE firm_id={f.firm.id} AND id={f.legal_case.id}")
        .update()
        .await?;
    let membership = membership_id(f.firm.id, f.collaborator.id).await?;
    let band = "associado_pleno";
    let id = direct_entry(
        f.firm.id,
        membership,
        f.legal_case.id,
        DAY,
        20,
        "Internal note",
        "aprovado",
        Some(25_000),
        Some(band),
    )
    .await?;
    let draft =
        invoicing::create_draft(f.firm.id, client.id, &[id], "2026-12-01", false, None, None, f.admin.id).await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={f.firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    invoicing::emit(f.firm.id, draft, category, "2026-12-31", DAY, f.admin.id).await?;
    let rotated_description = timesheets::encrypt_description("Ciphertext rotated")?;
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.timesheets_key_rotation = 'on'")
            .statement()
            .await?;
        tx.query("UPDATE time_entries SET description = $1 WHERE firm_id = $2 AND id = $3")
            .bind(rotated_description)
            .bind(f.firm.id)
            .bind(id)
            .update()
            .await?;
        Ok(())
    })
    .await?;
    assert!(
        query!("UPDATE time_entries SET minutes = 21 WHERE firm_id = {f.firm.id} AND id = {id}")
            .update()
            .await
            .is_err()
    );
    let rotation_mutation = db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.timesheets_key_rotation = 'on'")
            .statement()
            .await?;
        tx.query("UPDATE time_entries SET minutes = 21 WHERE firm_id = $1 AND id = $2")
            .bind(f.firm.id)
            .bind(id)
            .update()
            .await
    })
    .await;
    assert!(rotation_mutation.is_err(), "rotation must not change billed minutes");
    assert!(
        query!("DELETE FROM time_entries WHERE firm_id = {f.firm.id} AND id = {id}")
            .delete()
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn sealed_case_logging_returns_404_without_visibility_and_records_authorized_views(
    app: Application,
) -> laravel::Result<()> {
    let f = setup().await?;
    let mut legal_case = LegalCase::find_or_fail(f.legal_case.id).await?;
    legal_case.seal(f.admin.id).await?;
    create_http_entry(&app, &f.collaborator, legal_case.id, DAY, "60")
        .await
        .assert_status(404);
    create_http_entry(&app, &f.supervised, legal_case.id, DAY, "60")
        .await
        .assert_status(404);
    create_http_entry(&app, &f.admin, legal_case.id, DAY, "60")
        .await
        .assert_redirect();
    let count: i64 = query!("SELECT count(*) FROM sealed_case_views WHERE firm_id = {f.firm.id} AND legal_case_id = {legal_case.id} AND surface = {SURFACE_TIMESHEET}")
        .scalar().await?.unwrap_or_default();
    assert_eq!(count, 1);
    Ok(())
}

#[laravel::test]
async fn cross_firm_case_entry_and_membership_ids_return_404_before_other_validation(
    app: Application,
) -> laravel::Result<()> {
    let f = setup().await?;
    let other_firm = Firm::factory().create().await?;
    let other_case = create!(LegalCase::factory() { firm_id: other_firm.id }).await?;
    let other_member = query!(
        "INSERT INTO firm_user (firm_id, user_id, profile_id, active)
         SELECT {other_firm.id}, {f.admin.id}, id, true FROM profiles WHERE name = 'Administrator' RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let other_entry = direct_entry(
        other_firm.id,
        other_member,
        other_case.id,
        DAY,
        30,
        "private",
        "rascunho",
        None,
        None,
    )
    .await?;
    app.post("/erp/horas")
        .acting_as(&f.admin)
        .json(json!({"legal_case_id":other_case.id,"duration":"invalid","billable":"not-a-bool"}))
        .await
        .assert_status(404);
    app.put(format!("/erp/horas/{other_entry}"))
        .acting_as(&f.admin)
        .json(json!({"duration":"invalid"}))
        .await
        .assert_status(404);
    app.post("/erp/horas/tarifas/membros")
        .acting_as(&f.admin)
        .json(json!({"membership_id":other_member,"hourly_rate_cents":"bad"}))
        .await
        .assert_status(404);
    Ok(())
}
