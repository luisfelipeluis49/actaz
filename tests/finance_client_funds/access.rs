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

#[laravel::test]
async fn sealed_case_fund_rows_are_masked_or_hidden_without_case_access(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let viewer = user("supervisionado").await?;
    grant(firm.id, viewer.id, "finance.view").await?;
    grant(firm.id, viewer.id, "finance.manage").await?;
    let contact = client(firm.id, "Cliente processo restrito").await?;
    let mut legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(contact),
        title: "Caso reservado para o teste",
    })
    .await?;
    legal_case.seal(admin.id).await?;
    let agreement_id = case_fees::create_agreement(
        firm.id,
        case_fees::NewAgreement {
            case_id: legal_case.id,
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
            membership_id: member_id,
            actor_id: admin.id,
        },
    )
    .await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let receipt_id = receipt(
        firm.id,
        &admin,
        member_id,
        contact,
        holding,
        Some(legal_case.id),
        "2027-05-10",
        1_200,
    )
    .await?;
    let statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "SEGREDO-TESTE",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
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
    app.post(format!("{PATH}/prestacoes"))
        .acting_as(&viewer)
        .json(json!({
            "receipt_ids": [receipt_id], "authorization_id": null, "expense_ids": [],
            "holding_account_id": holding, "firm_account_id": office, "destination_account_id": office,
            "fee_cents": "0", "tax_cents": "0", "transferred_on": "2027-05-18", "proof_reference": "oculto"
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/prestacoes"))
        .acting_as(&viewer)
        .json(json!({
            "receipt_ids": [receipt_id], "authorization_id": null,
            "case_fee_agreement_id": agreement_id, "fee_cents": "not validated", "expense_ids": [],
            "holding_account_id": holding, "firm_account_id": office, "destination_account_id": office
        }))
        .await
        .assert_status(404);
    app.get(format!("{PATH}/prestacoes.csv"))
        .acting_as(&viewer)
        .await
        .assert_status(403);
    grant(firm.id, viewer.id, "exportar.dados").await?;
    let csv = app.get(format!("{PATH}/prestacoes.csv")).acting_as(&viewer).await;
    assert!(!csv.text().contains("SEGREDO-TESTE"));
    Ok(())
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

#[laravel::test]
async fn cross_firm_contact_case_receipt_authorization_statement_expense_and_accounts_are_404(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let local_client = client(firm.id, "Cliente local").await?;
    let local_holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia local").await?;
    let local_office = account(firm.id, &admin, "banco", "Conta local").await?;
    let local_receipt = receipt(
        firm.id,
        &admin,
        member_id,
        local_client,
        local_holding,
        None,
        "2027-05-10",
        9_000,
    )
    .await?;

    let other = Firm::factory().create().await?;
    let other_member = query!(
        "INSERT INTO firm_user(firm_id,user_id,profile_id,active)
        SELECT {other.id},{admin.id},id,true FROM profiles WHERE name='Administrator' RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    query!(
        "INSERT INTO finance_categories(firm_id,code,name,nature) VALUES
        ({other.id},'valores_terceiros','Valores de terceiros','passivo_terceiros'),
        ({other.id},'honorarios_contratuais','Honorários contratuais','receita'),
        ({other.id},'reembolso_despesas','Reembolso de despesas','receita'),
        ({other.id},'custas_adiantadas','Custas adiantadas','despesa')
        ON CONFLICT(firm_id,code) DO NOTHING"
    )
    .insert()
    .await?;
    let foreign_client = client(other.id, "Cliente de outra firma").await?;
    let foreign_case = create!(LegalCase::factory() { firm_id: other.id, contact_id: Some(foreign_client) }).await?;
    let foreign_fee_agreement = case_fees::create_agreement(
        other.id,
        case_fees::NewAgreement {
            case_id: foreign_case.id,
            client_contact_id: Some(foreign_client),
            fee_kind: "contratual_fixo",
            amount_cents: Some(1_000),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: Some("Contrato de outra firma"),
            contract_reference_date: Some("2027-05-01"),
            contract_filed_on: Some("2027-05-02"),
            retention_clause: Some("Cláusula estrangeira"),
            effective_on: "2027-05-01",
            membership_id: other_member,
            actor_id: admin.id,
        },
    )
    .await?;
    let foreign_holding = account(other.id, &admin, "transitoria_terceiros", "Custódia estrangeira").await?;
    let foreign_receipt = receipt(
        other.id,
        &admin,
        other_member,
        foreign_client,
        foreign_holding,
        Some(foreign_case.id),
        "2027-05-10",
        4_000,
    )
    .await?;
    let foreign_authorization = client_funds::create_fee_authorization(
        other.id,
        foreign_client,
        Some(foreign_case.id),
        "autorizacao_especial",
        "Documento estrangeiro",
        None,
        Some("2027-05-10"),
        other_member,
        admin.id,
    )
    .await?;
    let foreign_statement = client_funds::create_statement(
        other.id,
        client_funds::NewStatement {
            receipt_ids: &[foreign_receipt],
            fee_cents: 0,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: foreign_holding,
            firm_account_id: foreign_holding,
            destination_account_id: foreign_holding,
            transferred_on: "2027-05-18",
            proof_reference: "foreign",
            created_by: other_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let foreign_expense = case_expenses::create(
        other.id,
        case_expenses::NewExpense {
            legal_case_id: foreign_case.id,
            incurred_on: "2027-05-01",
            amount_cents: 500,
            category_id: category(other.id, "custas_adiantadas").await?,
            description: "Despesa estrangeira",
            supplier: None,
            reimbursable: true,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-05-01"),
            payment_account_id: None,
            created_by: other_member,
            audit_user_id: admin.id,
        },
    )
    .await?;

    let actor = admin.clone();
    app.post(format!("{PATH}/recebimentos"))
        .acting_as(&actor)
        .json(json!({
            "contact_id": foreign_client, "legal_case_id": null, "account_id": local_holding,
            "origin": "levantamento", "gross_cents": "100", "cleared_on": "2027-05-10", "description": "x"
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/recebimentos"))
        .acting_as(&actor)
        .json(json!({
            "contact_id": local_client, "legal_case_id": foreign_case.id, "account_id": local_holding,
            "origin": "levantamento", "gross_cents": "100", "cleared_on": "2027-05-10", "description": "x"
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/recebimentos"))
        .acting_as(&actor)
        .json(json!({
            "contact_id": local_client, "legal_case_id": null, "account_id": foreign_holding,
            "origin": "levantamento", "gross_cents": "100", "cleared_on": "2027-05-10", "description": "x"
        }))
        .await
        .assert_status(404);

    app.post(format!("{PATH}/prestacoes"))
        .acting_as(&actor)
        .json(json!({
            "receipt_ids": [foreign_receipt], "authorization_id": null, "expense_ids": [],
            "holding_account_id": local_holding, "firm_account_id": local_office, "destination_account_id": local_office
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/prestacoes"))
        .acting_as(&actor)
        .json(json!({
            "receipt_ids": [local_receipt], "authorization_id": null,
            "case_fee_agreement_id": foreign_fee_agreement, "fee_cents": "not validated", "expense_ids": [],
            "holding_account_id": local_holding, "firm_account_id": local_office, "destination_account_id": local_office
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/prestacoes"))
        .acting_as(&actor)
        .json(json!({
            "receipt_ids": [local_receipt], "authorization_id": foreign_authorization, "expense_ids": [],
            "holding_account_id": local_holding, "firm_account_id": local_office, "destination_account_id": local_office
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/prestacoes"))
        .acting_as(&actor)
        .json(json!({
            "receipt_ids": [local_receipt], "authorization_id": null, "expense_ids": [foreign_expense],
            "holding_account_id": local_holding, "firm_account_id": local_office, "destination_account_id": local_office
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/prestacoes")).acting_as(&actor).json(json!({
        "receipt_ids": [local_receipt], "authorization_id": null, "expense_ids": [],
        "holding_account_id": foreign_holding, "firm_account_id": local_office, "destination_account_id": local_office
    })).await.assert_status(404);
    app.post(format!("{PATH}/autorizacoes/{foreign_authorization}/revogar"))
        .acting_as(&actor)
        .await
        .assert_status(404);
    app.get(format!("{PATH}/prestacoes/{foreign_statement}"))
        .acting_as(&actor)
        .await
        .assert_status(404);
    Ok(())
}
