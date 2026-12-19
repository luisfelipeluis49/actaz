use super::{TITLES, account, grant_finance, settle, settlement_of, setup, title};
use crate::common::finance::{category, member_id, user};
use app::models::{Contact, Firm, FirmUser, LegalCase, Profile, User};
use app::services::finance;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// Ids of the local firm, its hidden sealed case and title, and the foreign firm the tests probe.
#[derive(Clone, Copy)]
struct Ctx {
    firm_id: i64,
    other_id: i64,
    local_account: i64,
    local_category: i64,
    hidden_contact_id: i64,
    case_id: i64,
    hidden_id: i64,
    other_account: i64,
    other_category: i64,
    other_revenue_category: i64,
    other_contact_id: i64,
    other_case_id: i64,
}

/// A second firm where the admin is also a member, with an account, categories, a contact and a case.
async fn seed_other_firm(c: &mut Ctx, admin: &User) -> laravel::Result<()> {
    let other = create!(Firm::factory(){name:"Outra firma"}).await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    create!(FirmUser {
        firm_id: other.id,
        user_id: admin.id,
        profile_id: admin_profile.id,
        active: true
    })
    .await?;
    c.other_id = other.id;
    c.other_account = account(other.id, admin, "Conta estrangeira").await?;
    c.other_category = category(other.id, "aluguel").await?;
    c.other_revenue_category = category(other.id, "honorarios_contratuais").await?;
    c.other_contact_id = create!(Contact::factory(){firm_id:other.id,name:"Contato estrangeiro"})
        .await?
        .id;
    c.other_case_id = create!(LegalCase::factory(){firm_id:other.id,title:"Processo estrangeiro"})
        .await?
        .id;
    Ok(())
}

async fn revoke_case_visibility(firm_id: i64, case_id: i64, supervised: &User) -> laravel::Result<()> {
    let supervised_id = supervised.id;
    query!("DELETE FROM case_members WHERE firm_id={firm_id} AND legal_case_id={case_id} AND user_id={supervised_id}")
        .delete()
        .await?;
    let supervised_profile =
        query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={supervised_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    query!("DELETE FROM profile_permission WHERE profile_id={supervised_profile} AND permission_id=(SELECT id FROM permissions WHERE key='law.cases.all.view')").delete().await?;
    Ok(())
}

/// A sealed case with a settled-then-undone title the supervised member can no longer see.
async fn seed_hidden_title(c: &mut Ctx, admin: &User, supervised: &User) -> laravel::Result<()> {
    let firm_id = c.firm_id;
    c.local_account = account(firm_id, admin, "Conta local").await?;
    c.local_category = category(firm_id, "honorarios_contratuais").await?;
    let hidden_contact = create!(Contact::factory(){firm_id:firm_id,name:"Cliente confidencial"}).await?;
    let mut case=create!(LegalCase::factory(){firm_id:firm_id,contact_id:Some(hidden_contact.id),title:"Caso confidencial",case_number:"4000001-11.2027.8.26.0100"}).await?;
    case.seal(admin.id).await?;
    c.hidden_contact_id = hidden_contact.id;
    c.case_id = case.id;
    c.hidden_id = title(
        firm_id,
        admin,
        "receber",
        c.local_category,
        1_000,
        "2027-03-01",
        1,
        Some(hidden_contact.id),
        Some(case.id),
    )
    .await?[0];
    let settled_entry_id = settle(firm_id, c.hidden_id, admin, c.local_account, 1_000, 0, 0, "2027-02-01").await?;
    let settlement_id = settlement_of(firm_id, settled_entry_id).await?;
    finance::undo_title_settlement(
        firm_id,
        settlement_id,
        member_id(firm_id, admin.id).await?,
        admin.id,
        "2027-02-02",
    )
    .await?;
    revoke_case_visibility(firm_id, c.case_id, supervised).await?;
    Ok(())
}

async fn assert_hidden_case_is_masked_in_list_and_ledger(app: &Application, supervised: &User) {
    let list = app.get(format!("{TITLES}?kind=receber")).acting_as(supervised).await;
    list.assert_status(200);
    let list_view = list.assert_ok().assert_inertia();
    list_view
        .equals("titles.0.description", "Processo restrito")
        .equals("titles.0.case_reference", "Processo restrito")
        .equals("titles.0.contact_name", "Processo restrito");
    assert!(list_view.prop("titles.0.legal_case_id").is_none());
    assert!(
        list_view
            .prop("titles.0.document_number")
            .is_some_and(|value| value.is_null())
    );
    assert!(list.text().contains("Processo restrito"));
    assert!(!list.text().contains("DOC-47"));
    assert!(!list.text().contains("4000001-11.2027.8.26.0100"));
    assert!(!list.text().contains("Cliente confidencial"));
    let ledger = app.get("/erp/financeiro").acting_as(supervised).await;
    ledger
        .assert_ok()
        .assert_inertia()
        .equals("entries.0.reversal_reason", "Processo restrito");
    assert!(!ledger.text().contains("Estorno de baixa"));
    assert!(!ledger.text().contains("Cliente confidencial"));
}

async fn assert_csv_needs_export_permission_and_masks_hidden_case(
    app: &Application,
    c: &Ctx,
    supervised: &User,
) -> laravel::Result<()> {
    let (firm_id, supervised_id) = (c.firm_id, supervised.id);
    app.get("/erp/financeiro/titulos.csv?kind=receber")
        .acting_as(supervised)
        .await
        .assert_status(403);
    let sup_profile = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={supervised_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let export_perm = query!("SELECT id FROM permissions WHERE key='exportar.dados'")
        .scalar::<i64>()
        .await?
        .unwrap();
    query!("INSERT INTO profile_permission (profile_id, permission_id) VALUES ({sup_profile}, {export_perm}) ON CONFLICT DO NOTHING")
        .statement()
        .await?;
    let csv = app
        .get("/erp/financeiro/titulos.csv?kind=receber")
        .acting_as(supervised)
        .await;
    assert!(csv.text().contains("Processo restrito"));
    assert!(!csv.text().contains("DOC-47"));
    assert!(!csv.text().contains("4000001-11.2027.8.26.0100"));
    assert!(!csv.text().contains("Cliente confidencial"));
    Ok(())
}

async fn assert_hidden_contact_filters_find_nothing(app: &Application, c: &Ctx, supervised: &User) {
    let hidden_id = c.hidden_id;
    let filtered_list = app
        .get(format!("{TITLES}?kind=receber&contact_id={}", c.hidden_contact_id))
        .acting_as(supervised)
        .await;
    filtered_list.assert_ok().assert_inertia();
    assert!(filtered_list.assert_inertia().prop("titles.0.id").is_none());
    let filtered_csv = app
        .get(format!(
            "/erp/financeiro/titulos.csv?kind=receber&contact_id={}",
            c.hidden_contact_id
        ))
        .acting_as(supervised)
        .await;
    assert!(
        filtered_csv
            .assert_ok()
            .text()
            .lines()
            .all(|line| !line.starts_with(&format!("{hidden_id},")))
    );
}

async fn assert_foreign_ids_and_invalid_kinds_are_not_found(app: &Application, c: &Ctx, admin: &User) {
    let (other_category, local_category, local_account) = (c.other_category, c.local_category, c.local_account);
    for (key, value) in [
        ("category_id", other_category),
        ("default_account_id", c.other_account),
        ("contact_id", c.other_contact_id),
        ("legal_case_id", c.other_case_id),
    ] {
        let mut payload = json!({"kind":"receber","category_id":local_category,"default_account_id":local_account,"description":"teste","issued_on":"2027-01-01","due_on":"2027-03-01","competence_month":"2027-01-01","amount_brl":"1,00","installments":1});
        payload[key] = json!(value);
        app.post(TITLES).acting_as(admin).json(payload).await.assert_status(404);
    }
    app.post(TITLES)
        .acting_as(admin)
        .json(json!({"kind":"invalido","category_id":other_category}))
        .await
        .assert_status(404);
    app.get(format!("{TITLES}?kind=invalido&category_id={other_category}"))
        .acting_as(admin)
        .await
        .assert_status(404);
    app.get(format!("{TITLES}.csv?kind=invalido&category_id={other_category}"))
        .acting_as(admin)
        .await
        .assert_status(404);
}

async fn assert_hidden_title_routes_are_not_found(
    app: &Application,
    c: &Ctx,
    admin: &User,
    supervised: &User,
) -> laravel::Result<()> {
    let (firm_id, hidden_id, local_account, local_category) =
        (c.firm_id, c.hidden_id, c.local_account, c.local_category);
    let local_title = title(
        firm_id,
        admin,
        "receber",
        local_category,
        2_000,
        "2027-04-01",
        1,
        None,
        None,
    )
    .await?[0];
    app.post(format!("{TITLES}/{local_title}/baixas"))
        .acting_as(admin)
        .json(json!({"account_id":c.other_account,"principal_brl":"1,00","acrescimo_brl":"0,00","desconto_brl":"0,00","paid_on":"2027-03-01"}))
        .await
        .assert_status(404);
    app.post(TITLES).acting_as(supervised).json(json!({"kind":"receber","category_id":local_category,"description":"não pode","issued_on":"bad","due_on":"bad","competence_month":"bad","amount_brl":"bad","installments":1,"legal_case_id":c.case_id})).await.assert_status(404);
    let hidden_entry = settle(firm_id, hidden_id, admin, local_account, 500, 0, 0, "2027-03-02").await?;
    let hidden_settlement = settlement_of(firm_id, hidden_entry).await?;
    let ledger = app
        .get("/erp/financeiro")
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert!(ledger.prop("entries").unwrap().as_array().unwrap().iter().any(|entry| {
        entry["id"] == json!(hidden_entry) && entry["active_title_settlement_id"] == json!(hidden_settlement)
    }));
    assert_supervised_cannot_act_on_hidden_title(app, c, supervised, hidden_settlement).await;
    Ok(())
}

async fn assert_supervised_cannot_act_on_hidden_title(
    app: &Application,
    c: &Ctx,
    supervised: &User,
    hidden_settlement: i64,
) {
    let (hidden_id, local_account) = (c.hidden_id, c.local_account);
    app.post(format!("{TITLES}/{hidden_id}/baixas"))
        .acting_as(supervised)
        .json(json!({"account_id":local_account,"principal_brl":"1,00","acrescimo_brl":"0,00","desconto_brl":"0,00","paid_on":"2027-03-03"}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{hidden_id}/cancelamentos"))
        .acting_as(supervised)
        .json(json!({"reason":"Cancelamento"}))
        .await
        .assert_status(404);
    app.post(format!("/erp/financeiro/baixas/{hidden_settlement}/estornos"))
        .acting_as(supervised)
        .await
        .assert_status(404);
}

async fn assert_foreign_firm_title_routes_are_not_found(
    app: &Application,
    c: &Ctx,
    admin: &User,
) -> laravel::Result<()> {
    let (other_id, other_account) = (c.other_id, c.other_account);
    let foreign_title = title(
        other_id,
        admin,
        "receber",
        c.other_revenue_category,
        500,
        "2027-03-01",
        1,
        None,
        None,
    )
    .await?[0];
    app.post(format!("{TITLES}/{foreign_title}/baixas"))
        .acting_as(admin)
        .json(json!({}))
        .await
        .assert_status(404);
    let foreign_entry = settle(other_id, foreign_title, admin, other_account, 500, 0, 0, "2027-03-02").await?;
    let foreign_settlement = settlement_of(other_id, foreign_entry).await?;
    app.post(format!("/erp/financeiro/baixas/{foreign_settlement}/estornos"))
        .acting_as(admin)
        .await
        .assert_status(404);
    Ok(())
}

async fn assert_permissions_gate_the_routes(app: &Application, c: &Ctx, admin: &User) -> laravel::Result<()> {
    let firm_id = c.firm_id;
    let collaborator = user("colaborador").await?;
    let collaborator_profile =
        query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={collaborator.id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    query!("DELETE FROM profile_permission WHERE profile_id={collaborator_profile} AND permission_id=(SELECT id FROM permissions WHERE key='finance.view')").delete().await?;
    app.get(TITLES).acting_as(&collaborator).await.assert_status(403);
    app.post(TITLES)
        .acting_as(&collaborator)
        .json(json!({}))
        .await
        .assert_status(403);
    let created=app.post(TITLES).acting_as(admin).json(json!({"kind":"pagar","category_id":category(firm_id,"aluguel").await?,
        "description":"Criado pela rota","issued_on":"2027-01-01","due_on":"2027-05-01","competence_month":"2027-01-01","amount_brl":"12,34","installments":1})).await;
    created.assert_redirect();
    Ok(())
}

#[laravel::test]
async fn finance_pages_mask_hidden_case_and_enforce_tenant_ids_and_permissions(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, supervised) = setup().await?;
    grant_finance(firm.id, supervised.id).await?;
    let mut c = Ctx {
        firm_id: firm.id,
        other_id: 0,
        local_account: 0,
        local_category: 0,
        hidden_contact_id: 0,
        case_id: 0,
        hidden_id: 0,
        other_account: 0,
        other_category: 0,
        other_revenue_category: 0,
        other_contact_id: 0,
        other_case_id: 0,
    };
    seed_other_firm(&mut c, &admin).await?;
    seed_hidden_title(&mut c, &admin, &supervised).await?;
    assert_hidden_case_is_masked_in_list_and_ledger(&app, &supervised).await;
    assert_csv_needs_export_permission_and_masks_hidden_case(&app, &c, &supervised).await?;
    assert_hidden_contact_filters_find_nothing(&app, &c, &supervised).await;
    assert_foreign_ids_and_invalid_kinds_are_not_found(&app, &c, &admin).await;
    assert_hidden_title_routes_are_not_found(&app, &c, &admin, &supervised).await?;
    assert_foreign_firm_title_routes_are_not_found(&app, &c, &admin).await?;
    assert_permissions_gate_the_routes(&app, &c, &admin).await?;
    let hidden_id = c.hidden_id;
    assert_eq!(
        query!("SELECT count(*) FROM finance_titles WHERE firm_id={firm.id} AND id={hidden_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    Ok(())
}
