use super::*;

#[laravel::test]
async fn permissions_and_cross_firm_ids_are_checked_before_mutation(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let supervised = user("supervisionado").await?;
    app.get(PATH).acting_as(&supervised).await.assert_status(403);
    let other = Firm::factory().create().await?;
    let foreign = client(other.id, "Outro cliente").await?;
    let account_id = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let result = client_funds::create_receipt(
        firm.id,
        client_funds::NewReceipt {
            contact_id: foreign,
            legal_case_id: None,
            origin: "levantamento",
            gross_cents: 100,
            cleared_on: "2027-05-10",
            description: "teste",
            account_id,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert_eq!(result.unwrap_err().status(), 404);
    Ok(())
}

async fn restricted_viewer(firm_id: i64) -> laravel::Result<User> {
    let viewer = user("supervisionado").await?;
    grant(firm_id, viewer.id, "finance.view").await?;
    grant(firm_id, viewer.id, "finance.manage").await?;
    Ok(viewer)
}

async fn seal_case(firm_id: i64, admin: &User, contact: i64) -> laravel::Result<i64> {
    let mut legal_case = create!(LegalCase::factory() {
        firm_id,
        contact_id: Some(contact),
        title: "Caso reservado para o teste",
    })
    .await?;
    legal_case.seal(admin.id).await?;
    Ok(legal_case.id)
}

async fn sealed_agreement(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    contact: i64,
    case_id: i64,
) -> laravel::Result<i64> {
    case_fees::create_agreement(
        firm_id,
        case_fees::NewAgreement {
            case_id,
            client_contact_id: Some(contact),
            fee_kind: "contratual_fixo",
            amount_cents: Some(1_000),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: Some("Contrato restrito"),
            contract_reference_date: Some("2027-05-01"),
            contract_filed_on: Some("2027-05-02"),
            retention_clause: Some("Cláusula restrita de retenção"),
            effective_on: "2027-05-01",
            previous_fee: case_fees::PreviousFee {
                adds: Some(false),
                replaced: &[],
            },
            membership_id: member_id,
            actor_id: admin.id,
        },
    )
    .await
}

async fn assert_csv_export_gated(app: &Application, firm_id: i64, viewer: &User) -> laravel::Result<()> {
    app.get(format!("{PATH}/prestacoes.csv"))
        .acting_as(viewer)
        .await
        .assert_status(403);
    grant(firm_id, viewer.id, "exportar.dados").await?;
    let csv = app.get(format!("{PATH}/prestacoes.csv")).acting_as(viewer).await;
    assert!(!csv.text().contains("SEGREDO-TESTE"));
    Ok(())
}

async fn restricted_statement(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    receipt_id: i64,
    accounts: (i64, i64),
) -> laravel::Result<i64> {
    client_funds::create_statement(
        firm_id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            fee_for: None,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: accounts.0,
            firm_account_id: accounts.1,
            destination_account_id: accounts.1,
            transferred_on: "2027-05-18",
            proof_reference: "SEGREDO-TESTE",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await
}

async fn assert_restricted_writes_404(
    app: &Application,
    viewer: &User,
    receipt_id: i64,
    accounts: (i64, i64),
    agreement_id: i64,
) {
    let (holding, office) = accounts;
    app.post(format!("{PATH}/prestacoes"))
        .acting_as(viewer)
        .json(json!({
            "receipt_ids": [receipt_id], "authorization_id": null, "expense_ids": [],
            "holding_account_id": holding, "firm_account_id": office, "destination_account_id": office,
            "fee_cents": "0", "tax_cents": "0", "transferred_on": "2027-05-18", "proof_reference": "oculto"
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/prestacoes"))
        .acting_as(viewer)
        .json(json!({
            "receipt_ids": [receipt_id], "authorization_id": null,
            "case_fee_agreement_id": agreement_id, "fee_cents": "not validated", "expense_ids": [],
            "holding_account_id": holding, "firm_account_id": office, "destination_account_id": office
        }))
        .await
        .assert_status(404);
}

#[laravel::test]
async fn sealed_case_fund_rows_are_masked_or_hidden_without_case_access(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let viewer = restricted_viewer(firm.id).await?;
    let contact = client(firm.id, "Cliente processo restrito").await?;
    let case_id = seal_case(firm.id, &admin, contact).await?;
    let agreement_id = sealed_agreement(firm.id, &admin, member_id, contact, case_id).await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(case_id),
        "2027-05-10",
        1_200,
    )
    .await?;
    let statement_id = restricted_statement(firm.id, &admin, member_id, receipt_id, (holding, office)).await?;
    let page = app.get(PATH).acting_as(&viewer).await;
    page.assert_ok()
        .assert_inertia()
        .equals("receipts.0.case_reference", "Processo restrito")
        .equals("receipts.0.legal_case_id", serde_json::Value::Null)
        .equals("receipts.0.description", "Processo restrito");
    assert!(!page.text().contains("Caso reservado para o teste"));
    app.get(format!("{PATH}/prestacoes/{statement_id}"))
        .acting_as(&viewer)
        .await
        .assert_status(404);
    assert_restricted_writes_404(&app, &viewer, receipt_id, (holding, office), agreement_id).await;
    assert_csv_export_gated(&app, firm.id, &viewer).await
}

#[laravel::test]
async fn revoking_a_sealed_case_authorization_requires_case_visibility(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let viewer = user("supervisionado").await?;
    grant(firm.id, viewer.id, "finance.view").await?;
    grant(firm.id, viewer.id, "finance.manage").await?;
    let contact = client(firm.id, "Cliente autorização restrita").await?;
    let mut legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    legal_case.seal(admin.id).await?;
    let authorization_id = client_funds::create_fee_authorization(
        firm.id,
        contact,
        Some(legal_case.id),
        "clausula_contratual",
        "Contrato reservado",
        Some("Cláusula restrita"),
        None,
        member_id,
        admin.id,
    )
    .await?;
    app.post(format!("{PATH}/autorizacoes/{authorization_id}/revogar"))
        .acting_as(&viewer)
        .await
        .assert_status(404);
    assert_eq!(
        query!("SELECT revoked_at FROM fee_retention_authorizations WHERE firm_id={firm.id} AND id={authorization_id}")
            .scalar::<Option<String>>()
            .await?,
        Some(None)
    );
    Ok(())
}

/// The title of an invoice names no case. The page needs the cases to offer it for the money of one of them (#519).
#[laravel::test]
async fn an_invoiced_fee_names_only_the_cases_that_the_person_sees(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente com duas faturas").await?;
    let open = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let sealed = seal_case(firm.id, &admin, contact).await?;
    let (_, open_title) = invoice_fee_title(firm.id, contact, open.id, member_id, admin.id).await?;
    let (_, sealed_title) = invoice_fee_title(firm.id, contact, sealed, member_id, admin.id).await?;
    let viewer = restricted_viewer(firm.id).await?;
    for (person, of_the_sealed) in [(&admin, json!([sealed])), (&viewer, json!([]))] {
        let page = app.get(PATH).acting_as(person).await.assert_ok().assert_inertia();
        let titles = page.prop("fee_titles").unwrap().as_array().unwrap().clone();
        let shown: Vec<_> = titles
            .iter()
            .map(|title| json!([title["id"], title["legal_case_id"], title["case_ids"]]))
            .collect();
        let expected = [
            json!([open_title, null, [open.id]]),
            json!([sealed_title, null, of_the_sealed]),
        ];
        assert_eq!(shown, expected);
    }
    Ok(())
}
