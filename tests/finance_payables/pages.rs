use super::{TITLES, account, grant_finance, settle, setup, title};
use crate::common::finance::{category, member_id, user};
use app::models::{Contact, Firm, FirmUser, LegalCase, Profile};
use app::services::finance;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn finance_pages_mask_hidden_case_and_enforce_tenant_ids_and_permissions(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, supervised) = setup().await?;
    grant_finance(firm.id, supervised.id).await?;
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
    let other_account = account(other.id, &admin, "Conta estrangeira").await?;
    let other_category = category(other.id, "aluguel").await?;
    let other_revenue_category = category(other.id, "honorarios_contratuais").await?;
    let other_contact = create!(Contact::factory(){firm_id:other.id,name:"Contato estrangeiro"}).await?;
    let other_case = create!(LegalCase::factory(){firm_id:other.id,title:"Processo estrangeiro"}).await?;
    let local_account = account(firm.id, &admin, "Conta local").await?;
    let local_category = category(firm.id, "honorarios_contratuais").await?;
    let hidden_contact = create!(Contact::factory(){firm_id:firm.id,name:"Cliente confidencial"}).await?;
    let mut case=create!(LegalCase::factory(){firm_id:firm.id,contact_id:Some(hidden_contact.id),title:"Caso confidencial",case_number:"4000001-11.2027.8.26.0100"}).await?;
    case.seal(admin.id).await?;
    let hidden_id = title(
        firm.id,
        &admin,
        "receber",
        local_category,
        1_000,
        "2027-03-01",
        1,
        Some(hidden_contact.id),
        Some(case.id),
    )
    .await?[0];
    let settled_entry_id = settle(firm.id, hidden_id, &admin, local_account, 1_000, 0, 0, "2027-02-01").await?;
    let settlement_id =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={settled_entry_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    finance::undo_title_settlement(
        firm.id,
        settlement_id,
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-02-02",
    )
    .await?;
    query!("DELETE FROM case_members WHERE firm_id={firm.id} AND legal_case_id={case.id} AND user_id={supervised.id}")
        .delete()
        .await?;
    let supervised_profile =
        query!("SELECT profile_id FROM firm_user WHERE firm_id={firm.id} AND user_id={supervised.id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    query!("DELETE FROM profile_permission WHERE profile_id={supervised_profile} AND permission_id=(SELECT id FROM permissions WHERE key='law.cases.all.view')").delete().await?;
    let list = app.get(format!("{TITLES}?kind=receber")).acting_as(&supervised).await;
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
    let ledger = app.get("/erp/financeiro").acting_as(&supervised).await;
    ledger
        .assert_ok()
        .assert_inertia()
        .equals("entries.0.reversal_reason", "Processo restrito");
    assert!(!ledger.text().contains("Estorno de baixa"));
    assert!(!ledger.text().contains("Cliente confidencial"));
    app.get("/erp/financeiro/titulos.csv?kind=receber")
        .acting_as(&supervised)
        .await
        .assert_status(403);
    let sup_profile = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm.id} AND user_id={supervised.id}")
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
        .acting_as(&supervised)
        .await;
    assert!(csv.text().contains("Processo restrito"));
    assert!(!csv.text().contains("DOC-47"));
    assert!(!csv.text().contains("4000001-11.2027.8.26.0100"));
    assert!(!csv.text().contains("Cliente confidencial"));
    let filtered_list = app
        .get(format!("{TITLES}?kind=receber&contact_id={}", hidden_contact.id))
        .acting_as(&supervised)
        .await;
    filtered_list.assert_ok().assert_inertia();
    assert!(filtered_list.assert_inertia().prop("titles.0.id").is_none());
    let filtered_csv = app
        .get(format!(
            "/erp/financeiro/titulos.csv?kind=receber&contact_id={}",
            hidden_contact.id
        ))
        .acting_as(&supervised)
        .await;
    assert!(
        filtered_csv
            .assert_ok()
            .text()
            .lines()
            .all(|line| !line.starts_with(&format!("{hidden_id},")))
    );
    for (key, value) in [
        ("category_id", other_category),
        ("default_account_id", other_account),
        ("contact_id", other_contact.id),
        ("legal_case_id", other_case.id),
    ] {
        let mut payload = json!({"kind":"receber","category_id":local_category,"default_account_id":local_account,"description":"teste","issued_on":"2027-01-01","due_on":"2027-03-01","competence_month":"2027-01-01","amount_brl":"1,00","installments":1});
        payload[key] = json!(value);
        app.post(TITLES)
            .acting_as(&admin)
            .json(payload)
            .await
            .assert_status(404);
    }
    app.post(TITLES)
        .acting_as(&admin)
        .json(json!({"kind":"invalido","category_id":other_category}))
        .await
        .assert_status(404);
    app.get(format!("{TITLES}?kind=invalido&category_id={other_category}"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.get(format!("{TITLES}.csv?kind=invalido&category_id={other_category}"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    let local_title = title(
        firm.id,
        &admin,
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
        .acting_as(&admin)
        .json(json!({"account_id":other_account,"principal_brl":"1,00","acrescimo_brl":"0,00","desconto_brl":"0,00","paid_on":"2027-03-01"}))
        .await
        .assert_status(404);
    app.post(TITLES).acting_as(&supervised).json(json!({"kind":"receber","category_id":local_category,"description":"não pode","issued_on":"bad","due_on":"bad","competence_month":"bad","amount_brl":"bad","installments":1,"legal_case_id":case.id})).await.assert_status(404);
    let hidden_entry = settle(firm.id, hidden_id, &admin, local_account, 500, 0, 0, "2027-03-02").await?;
    let hidden_settlement =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={hidden_entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let ledger = app
        .get("/erp/financeiro")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert!(ledger.prop("entries").unwrap().as_array().unwrap().iter().any(|entry| {
        entry["id"] == json!(hidden_entry) && entry["active_title_settlement_id"] == json!(hidden_settlement)
    }));
    app.post(format!("{TITLES}/{hidden_id}/baixas"))
        .acting_as(&supervised)
        .json(json!({"account_id":local_account,"principal_brl":"1,00","acrescimo_brl":"0,00","desconto_brl":"0,00","paid_on":"2027-03-03"}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{hidden_id}/cancelamentos"))
        .acting_as(&supervised)
        .json(json!({"reason":"Cancelamento"}))
        .await
        .assert_status(404);
    app.post(format!("/erp/financeiro/baixas/{hidden_settlement}/estornos"))
        .acting_as(&supervised)
        .await
        .assert_status(404);
    let foreign_title = title(
        other.id,
        &admin,
        "receber",
        other_revenue_category,
        500,
        "2027-03-01",
        1,
        None,
        None,
    )
    .await?[0];
    app.post(format!("{TITLES}/{foreign_title}/baixas"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(404);
    let foreign_entry = settle(other.id, foreign_title, &admin, other_account, 500, 0, 0, "2027-03-02").await?;
    let foreign_settlement =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={other.id} AND entry_id={foreign_entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    app.post(format!("/erp/financeiro/baixas/{foreign_settlement}/estornos"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    let collaborator = user("colaborador").await?;
    let collaborator_profile =
        query!("SELECT profile_id FROM firm_user WHERE firm_id={firm.id} AND user_id={collaborator.id}")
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
    let created=app.post(TITLES).acting_as(&admin).json(json!({"kind":"pagar","category_id":category(firm.id,"aluguel").await?,
        "description":"Criado pela rota","issued_on":"2027-01-01","due_on":"2027-05-01","competence_month":"2027-01-01","amount_brl":"12,34","installments":1})).await;
    created.assert_redirect();
    assert_eq!(
        query!("SELECT count(*) FROM finance_titles WHERE firm_id={firm.id} AND id={hidden_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    Ok(())
}
