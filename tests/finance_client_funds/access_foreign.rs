use super::*;

struct LocalFixture {
    client: i64,
    holding: i64,
    office: i64,
    receipt: i64,
}

struct ForeignFixture {
    client: i64,
    case_id: i64,
    agreement: i64,
    holding: i64,
    receipt: i64,
    authorization: i64,
    statement: i64,
    expense: i64,
}

async fn seed_local(firm_id: i64, admin: &User, member_id: i64) -> laravel::Result<LocalFixture> {
    let local_client = client(firm_id, "Cliente local").await?;
    let holding = account(firm_id, admin, "transitoria_terceiros", "Custódia local").await?;
    let office = account(firm_id, admin, "banco", "Conta local").await?;
    let receipt_id = receipt(
        firm_id,
        admin,
        member_id,
        local_client,
        holding,
        None,
        "2027-05-10",
        9_000,
    )
    .await?;
    Ok(LocalFixture {
        client: local_client,
        holding,
        office,
        receipt: receipt_id,
    })
}

async fn seed_other_firm_member(other_id: i64, admin_id: i64) -> laravel::Result<i64> {
    let other_member = query!(
        "INSERT INTO firm_user(firm_id,user_id,profile_id,active)
        SELECT {other_id},{admin_id},id,true FROM profiles WHERE name='Administrator' RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    query!(
        "INSERT INTO finance_categories(firm_id,code,name,nature) VALUES
        ({other_id},'valores_terceiros','Valores de terceiros','passivo_terceiros'),
        ({other_id},'honorarios_contratuais','Honorários contratuais','receita'),
        ({other_id},'reembolso_despesas','Reembolso de despesas','receita'),
        ({other_id},'custas_adiantadas','Custas adiantadas','despesa')
        ON CONFLICT(firm_id,code) DO NOTHING"
    )
    .insert()
    .await?;
    Ok(other_member)
}

async fn seed_foreign_case(other_id: i64, admin: &User, other_member: i64) -> laravel::Result<(i64, i64, i64)> {
    let foreign_client = client(other_id, "Cliente de outra firma").await?;
    let foreign_case = create!(LegalCase::factory() { firm_id: other_id, contact_id: Some(foreign_client) }).await?;
    let agreement = case_fees::create_agreement(
        other_id,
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
            previous_fee: case_fees::PreviousFee {
                adds: Some(false),
                replaced: &[],
            },
            membership_id: other_member,
            actor_id: admin.id,
        },
    )
    .await?;
    Ok((foreign_client, foreign_case.id, agreement))
}

async fn seed_foreign_statement(
    other_id: i64,
    admin: &User,
    other_member: i64,
    foreign_client: i64,
    case_id: i64,
) -> laravel::Result<(i64, i64, i64)> {
    let holding = account(other_id, admin, "transitoria_terceiros", "Custódia estrangeira").await?;
    let receipt_id = receipt(
        other_id,
        admin,
        other_member,
        foreign_client,
        holding,
        Some(case_id),
        "2027-05-10",
        4_000,
    )
    .await?;
    let statement = client_funds::NewStatement {
        receipt_ids: &[receipt_id],
        fee_cents: 0,
        fee_for: None,
        authorization_id: None,
        expense_ids: &[],
        tax_cents: 0,
        tax_description: None,
        holding_account_id: holding,
        firm_account_id: holding,
        destination_account_id: holding,
        transferred_on: "2027-05-18",
        proof_reference: "foreign",
        created_by: other_member,
        audit_user_id: admin.id,
    };
    let statement_id = client_funds::create_statement(other_id, statement).await?;
    Ok((holding, receipt_id, statement_id))
}

async fn seed_foreign_authorization_and_expense(
    other_id: i64,
    admin: &User,
    other_member: i64,
    foreign_client: i64,
    case_id: i64,
) -> laravel::Result<(i64, i64)> {
    let authorization_id = client_funds::create_fee_authorization(
        other_id,
        foreign_client,
        Some(case_id),
        "autorizacao_especial",
        "Documento estrangeiro",
        None,
        Some("2027-05-10"),
        other_member,
        admin.id,
    )
    .await?;
    let expense_id = case_expenses::create(
        other_id,
        case_expenses::NewExpense {
            legal_case_id: case_id,
            incurred_on: "2027-05-01",
            amount_cents: 500,
            category_id: category(other_id, "custas_adiantadas").await?,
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
    Ok((authorization_id, expense_id))
}

async fn seed_foreign(other_id: i64, admin: &User, other_member: i64) -> laravel::Result<ForeignFixture> {
    let (foreign_client, case_id, agreement) = seed_foreign_case(other_id, admin, other_member).await?;
    let (holding, receipt_id, statement_id) =
        seed_foreign_statement(other_id, admin, other_member, foreign_client, case_id).await?;
    let (authorization_id, expense_id) =
        seed_foreign_authorization_and_expense(other_id, admin, other_member, foreign_client, case_id).await?;
    Ok(ForeignFixture {
        client: foreign_client,
        case_id,
        agreement,
        holding,
        receipt: receipt_id,
        authorization: authorization_id,
        statement: statement_id,
        expense: expense_id,
    })
}

async fn assert_foreign_receipts_404(app: &Application, actor: &User, local: &LocalFixture, foreign: &ForeignFixture) {
    app.post(format!("{PATH}/recebimentos"))
        .acting_as(actor)
        .json(json!({
            "contact_id": foreign.client, "legal_case_id": null, "account_id": local.holding,
            "origin": "levantamento", "gross_cents": "100", "cleared_on": "2027-05-10", "description": "x"
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/recebimentos"))
        .acting_as(actor)
        .json(json!({
            "contact_id": local.client, "legal_case_id": foreign.case_id, "account_id": local.holding,
            "origin": "levantamento", "gross_cents": "100", "cleared_on": "2027-05-10", "description": "x"
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/recebimentos"))
        .acting_as(actor)
        .json(json!({
            "contact_id": local.client, "legal_case_id": null, "account_id": foreign.holding,
            "origin": "levantamento", "gross_cents": "100", "cleared_on": "2027-05-10", "description": "x"
        }))
        .await
        .assert_status(404);
}

async fn assert_foreign_prestacao_inputs_404(
    app: &Application,
    actor: &User,
    local: &LocalFixture,
    foreign: &ForeignFixture,
) {
    app.post(format!("{PATH}/prestacoes"))
        .acting_as(actor)
        .json(json!({
            "receipt_ids": [foreign.receipt], "authorization_id": null, "expense_ids": [],
            "holding_account_id": local.holding, "firm_account_id": local.office, "destination_account_id": local.office
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/prestacoes"))
        .acting_as(actor)
        .json(json!({
            "receipt_ids": [local.receipt], "authorization_id": null,
            "case_fee_agreement_id": foreign.agreement, "fee_cents": "not validated", "expense_ids": [],
            "holding_account_id": local.holding, "firm_account_id": local.office, "destination_account_id": local.office
        }))
        .await
        .assert_status(404);
}

async fn assert_foreign_prestacao_links_404(
    app: &Application,
    actor: &User,
    local: &LocalFixture,
    foreign: &ForeignFixture,
) {
    app.post(format!("{PATH}/prestacoes"))
        .acting_as(actor)
        .json(json!({
            "receipt_ids": [local.receipt], "authorization_id": foreign.authorization, "expense_ids": [],
            "holding_account_id": local.holding, "firm_account_id": local.office, "destination_account_id": local.office
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/prestacoes"))
        .acting_as(actor)
        .json(json!({
            "receipt_ids": [local.receipt], "authorization_id": null, "expense_ids": [foreign.expense],
            "holding_account_id": local.holding, "firm_account_id": local.office, "destination_account_id": local.office
        }))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/prestacoes")).acting_as(actor).json(json!({
        "receipt_ids": [local.receipt], "authorization_id": null, "expense_ids": [],
        "holding_account_id": foreign.holding, "firm_account_id": local.office, "destination_account_id": local.office
    })).await.assert_status(404);
}

#[laravel::test]
async fn cross_firm_contact_case_receipt_authorization_statement_expense_and_accounts_are_404(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let local = seed_local(firm.id, &admin, member_id).await?;
    let other = Firm::factory().create().await?;
    let other_member = seed_other_firm_member(other.id, admin.id).await?;
    let foreign = seed_foreign(other.id, &admin, other_member).await?;
    let actor = admin.clone();
    assert_foreign_receipts_404(&app, &actor, &local, &foreign).await;
    assert_foreign_prestacao_inputs_404(&app, &actor, &local, &foreign).await;
    assert_foreign_prestacao_links_404(&app, &actor, &local, &foreign).await;
    app.post(format!("{PATH}/autorizacoes/{}/revogar", foreign.authorization))
        .acting_as(&actor)
        .await
        .assert_status(404);
    app.get(format!("{PATH}/prestacoes/{}", foreign.statement))
        .acting_as(&actor)
        .await
        .assert_status(404);
    Ok(())
}
