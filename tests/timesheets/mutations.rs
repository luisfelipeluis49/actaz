use crate::common::members::member;
use app::models::legal_case::LegalCase;
use app::models::sealed_case_view::SURFACE_TIMESHEET;
use app::models::{Contact, Firm};
use app::services::{invoicing, timesheets};
use laravel::db;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{DAY, Fixture, create_http_entry, direct_entry, set_rate, setup};

#[laravel::test]
async fn entry_mutations_require_visibility_to_current_and_destination_cases(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    let membership = member(f.firm.id, f.collaborator.id).await?;
    let hidden_for_author = sealed_case_hidden_from(&f, f.autonomous.id).await?;
    let hidden_for_approver = sealed_case_hidden_from(&f, f.collaborator.id).await?;
    let (edit_id, delete_id, submit_id, reopen_id, approve_id) =
        seed_hidden_entries(&f, membership, hidden_for_author.id, hidden_for_approver.id).await?;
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

    assert_hidden_entry_mutations_404(&app, &f, [edit_id, delete_id, submit_id, reopen_id, approve_id]).await;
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

async fn sealed_case_hidden_from(f: &Fixture, viewer_id: i64) -> laravel::Result<LegalCase> {
    let mut legal_case = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        responsible_user_id: None,
    })
    .await?;
    legal_case.seal(viewer_id).await?;
    Ok(legal_case)
}

async fn hidden_entry(
    f: &Fixture,
    membership: i64,
    case_id: i64,
    description: &str,
    status: &str,
) -> laravel::Result<i64> {
    direct_entry(f.firm.id, membership, case_id, DAY, 20, description, status, None, None).await
}

async fn seed_hidden_entries(
    f: &Fixture,
    membership: i64,
    author_case_id: i64,
    approver_case_id: i64,
) -> laravel::Result<(i64, i64, i64, i64, i64)> {
    let edit_id = hidden_entry(f, membership, author_case_id, "entry hidden from author", "rascunho").await?;
    let delete_id = hidden_entry(f, membership, author_case_id, "entry hidden from author", "rascunho").await?;
    let submit_id = hidden_entry(f, membership, author_case_id, "entry hidden from author", "rascunho").await?;
    let reopen_id = direct_entry(
        f.firm.id,
        membership,
        author_case_id,
        DAY,
        20,
        "entry hidden from author",
        "aprovado",
        Some(25_000),
        Some("associado_pleno"),
    )
    .await?;
    let approve_id = hidden_entry(f, membership, approver_case_id, "entry hidden from approver", "enviado").await?;
    Ok((edit_id, delete_id, submit_id, reopen_id, approve_id))
}

async fn assert_hidden_entry_mutations_404(app: &Application, f: &Fixture, ids: [i64; 5]) {
    let [edit_id, delete_id, submit_id, reopen_id, approve_id] = ids;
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
}

#[laravel::test]
async fn only_author_edits_or_deletes_draft_and_sent_entries_and_approval_is_scoped(
    app: Application,
) -> laravel::Result<()> {
    let f = setup().await?;
    set_rate(f.firm.id, f.collaborator.id, 25_000).await?;
    assert_draft_is_author_only(&app, &f).await?;
    assert_sent_entry_is_scoped(&app, &f).await?;
    Ok(())
}

async fn assert_draft_is_author_only(app: &Application, f: &Fixture) -> laravel::Result<()> {
    create_http_entry(app, &f.collaborator, f.legal_case.id, DAY, "30")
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
    Ok(())
}

async fn assert_sent_entry_is_scoped(app: &Application, f: &Fixture) -> laravel::Result<()> {
    create_http_entry(app, &f.collaborator, f.legal_case.id, DAY, "30")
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
    let membership = member(f.firm.id, f.collaborator.id).await?;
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
    bill_entry(&f, client.id, id).await?;
    assert_billed_minutes_are_immutable(&f, id).await?;
    Ok(())
}

async fn bill_entry(f: &Fixture, client_id: i64, entry_id: i64) -> laravel::Result<()> {
    let draft = invoicing::create_draft(
        f.firm.id,
        client_id,
        &[entry_id],
        "2026-12-01",
        false,
        None,
        None,
        f.admin.id,
    )
    .await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={f.firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    invoicing::emit(f.firm.id, draft, category, "2026-12-31", DAY, f.admin.id).await?;
    Ok(())
}

async fn rotate_description_ciphertext(f: &Fixture, id: i64) -> laravel::Result<()> {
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
    Ok(())
}

async fn assert_billed_minutes_are_immutable(f: &Fixture, id: i64) -> laravel::Result<()> {
    rotate_description_ciphertext(f, id).await?;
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
    assert_cross_firm_ids_return_404(&app, &f, other_case.id, other_entry, other_member).await;
    Ok(())
}

async fn assert_cross_firm_ids_return_404(
    app: &Application,
    f: &Fixture,
    other_case_id: i64,
    other_entry: i64,
    other_member: i64,
) {
    app.post("/erp/horas")
        .acting_as(&f.admin)
        .json(json!({"legal_case_id":other_case_id,"duration":"invalid","billable":"not-a-bool"}))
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
}
