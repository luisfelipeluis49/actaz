use super::*;

#[laravel::test]
async fn destaque_requires_written_filed_agreement_and_warns_after_issuance(_: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup().await?;
    let membership_id = member(firm.id, admin.id).await?;
    assert_unfiled_agreement_blocks_destaque(&firm, &admin, legal_case.id, client_id, membership_id).await?;
    assert_ended_mandate_warnings(&firm, &admin, legal_case.id, client_id, membership_id).await?;
    Ok(())
}

async fn unsigned_agreement(
    firm: &Firm,
    admin: &User,
    case_id: i64,
    client_id: i64,
    membership: i64,
) -> laravel::Result<i64> {
    case_fees::create_agreement(
        firm.id,
        case_fees::NewAgreement {
            case_id,
            client_contact_id: Some(client_id),
            fee_kind: "contratual_fixo",
            amount_cents: Some(50_000),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: None,
            contract_reference_date: None,
            contract_filed_on: None,
            retention_clause: None,
            effective_on: "2027-01-01",
            previous_fee: case_fees::PreviousFee {
                adds: Some(false),
                replaced: &[],
            },
            membership_id: membership,
            actor_id: admin.id,
        },
    )
    .await
}

async fn signed_agreement(
    firm: &Firm,
    admin: &User,
    case_id: i64,
    client_id: i64,
    membership: i64,
    reference: &str,
) -> laravel::Result<i64> {
    case_fees::create_agreement(
        firm.id,
        case_fees::NewAgreement {
            case_id,
            client_contact_id: Some(client_id),
            fee_kind: "contratual_fixo",
            amount_cents: Some(100_000),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: Some(reference),
            contract_reference_date: Some("2027-01-10"),
            contract_filed_on: Some("2027-01-12"),
            retention_clause: None,
            effective_on: "2027-01-10",
            previous_fee: case_fees::PreviousFee {
                adds: Some(false),
                replaced: &[],
            },
            membership_id: membership,
            actor_id: admin.id,
        },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn contract_event(
    firm: &Firm,
    admin: &User,
    case_id: i64,
    agreement_id: i64,
    client_id: i64,
    membership: i64,
    amount_cents: i64,
    recognition_on: &str,
) -> laravel::Result<i64> {
    case_fees::create_event(
        firm.id,
        case_fees::NewFeeEvent {
            case_id,
            agreement_id: Some(agreement_id),
            kind: "contratual",
            amount_cents,
            recognition_on,
            fee_target: Some("nenhum"),
            client_contact_id: Some(client_id),
            opposing_contact_id: None,
            responsible_membership_id: Some(membership),
            evidence_reference: None,
            membership_id: membership,
            actor_id: admin.id,
        },
    )
    .await
}

async fn end_mandate(firm: &Firm, client_id: i64) -> laravel::Result<()> {
    query!("UPDATE contacts SET contract_mandate_ended_on='2027-02-15' WHERE firm_id={firm.id} AND id={client_id}")
        .update()
        .await?;
    Ok(())
}

async fn assert_unfiled_agreement_blocks_destaque(
    firm: &Firm,
    admin: &User,
    case_id: i64,
    client_id: i64,
    membership: i64,
) -> laravel::Result<()> {
    let no_contract = unsigned_agreement(firm, admin, case_id, client_id, membership).await?;
    let event_without_contract = contract_event(
        firm,
        admin,
        case_id,
        no_contract,
        client_id,
        membership,
        50_000,
        "2027-02-01",
    )
    .await?;
    let draft_without_contract = case_fees::create_destaque_request(
        firm.id,
        case_id,
        no_contract,
        event_without_contract,
        "RPV 1",
        membership,
        admin.id,
    )
    .await?;
    assert!(
        case_fees::ready_destaque_request(firm.id, draft_without_contract, false, admin.id)
            .await
            .is_err()
    );
    Ok(())
}

async fn assert_ended_mandate_warnings(
    firm: &Firm,
    admin: &User,
    case_id: i64,
    client_id: i64,
    membership: i64,
) -> laravel::Result<()> {
    let signed = signed_agreement(firm, admin, case_id, client_id, membership, "Contrato assinado 2").await?;
    let event_id = contract_event(
        firm,
        admin,
        case_id,
        signed,
        client_id,
        membership,
        100_000,
        "2027-02-01",
    )
    .await?;
    end_mandate(firm, client_id).await?;
    let request_id =
        case_fees::create_destaque_request(firm.id, case_id, signed, event_id, "Precatório 2", membership, admin.id)
            .await?;
    assert!(
        case_fees::ready_destaque_request(firm.id, request_id, false, admin.id)
            .await
            .is_err()
    );
    advance(firm.id, admin, event_id, "a_receber", None).await?;
    let warnings = case_fees::ready_destaque_request(firm.id, request_id, true, admin.id).await?;
    assert!(warnings.ended_mandate);
    assert!(warnings.issuance_already_recorded);
    Ok(())
}

#[laravel::test]
async fn destaque_http_rechecks_open_case_mandate_and_new_issuance_before_protocol(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup().await?;
    let membership_id = member(firm.id, admin.id).await?;
    let (agreement_id, event_id, request_id) =
        seed_destaque_request(&firm, &admin, legal_case.id, client_id, membership_id).await?;
    end_mandate(&firm, client_id).await?;
    assert_pronto_gated(&app, &admin, legal_case.id, request_id).await;
    receive_on(firm.id, &admin, event_id, "2027-03-01").await?;
    assert_protocolo_gated(&app, &admin, legal_case.id, request_id).await;
    assert_confirmed_while_case_active(&firm, legal_case.id, request_id).await?;
    let closed_case_request =
        close_case_and_request_destaque(&firm, &admin, legal_case.id, agreement_id, client_id, membership_id).await?;
    assert_pronto_gated(&app, &admin, legal_case.id, closed_case_request).await;
    Ok(())
}

async fn seed_destaque_request(
    firm: &Firm,
    admin: &User,
    legal_case_id: i64,
    client_id: i64,
    membership_id: i64,
) -> laravel::Result<(i64, i64, i64)> {
    let agreement_id = signed_agreement(
        firm,
        admin,
        legal_case_id,
        client_id,
        membership_id,
        "Contrato assinado",
    )
    .await?;
    let event_id = contract_event(
        firm,
        admin,
        legal_case_id,
        agreement_id,
        client_id,
        membership_id,
        100_000,
        "2027-02-01",
    )
    .await?;
    let request_id = case_fees::create_destaque_request(
        firm.id,
        legal_case_id,
        agreement_id,
        event_id,
        "RPV 2027-02",
        membership_id,
        admin.id,
    )
    .await?;
    Ok((agreement_id, event_id, request_id))
}

fn destaque_url(case_id: i64, request_id: i64, step: &str) -> String {
    format!("/erp/juridico/cases/{case_id}/honorarios/destaques/{request_id}/{step}")
}

async fn post_rejected(app: &Application, admin: &User, url: String, body: serde_json::Value) {
    app.post(url).acting_as(admin).json(body).await.assert_status(422);
}

async fn post_redirects(app: &Application, admin: &User, url: String, body: serde_json::Value) {
    app.post(url).acting_as(admin).json(body).await.assert_redirect();
}

async fn assert_pronto_gated(app: &Application, admin: &User, case_id: i64, request_id: i64) {
    post_rejected(app, admin, destaque_url(case_id, request_id, "pronto"), json!({})).await;
    post_redirects(
        app,
        admin,
        destaque_url(case_id, request_id, "pronto"),
        json!({"confirm_ended_mandate":true}),
    )
    .await;
}

async fn assert_protocolo_gated(app: &Application, admin: &User, case_id: i64, request_id: i64) {
    post_rejected(
        app,
        admin,
        destaque_url(case_id, request_id, "protocolo"),
        json!({"confirm_ended_mandate":true}),
    )
    .await;
    post_redirects(
        app,
        admin,
        destaque_url(case_id, request_id, "protocolo"),
        json!({"confirm_ended_mandate":true,"confirm_issuance_already_recorded":true}),
    )
    .await;
}

async fn assert_confirmed_while_case_active(firm: &Firm, case_id: i64, request_id: i64) -> laravel::Result<()> {
    let confirmed = query!("SELECT ended_mandate_confirmed,issuance_already_recorded_confirmed FROM case_fee_destaque_requests WHERE firm_id={firm.id} AND id={request_id}")
        .select_one_as::<(bool,bool)>().await?.expect("destaque confirmations");
    assert_eq!(confirmed, (true, true));
    assert_eq!(
        query!("SELECT status FROM legal_cases WHERE firm_id={firm.id} AND id={case_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("active")
    );
    Ok(())
}

async fn close_case_and_request_destaque(
    firm: &Firm,
    admin: &User,
    case_id: i64,
    agreement_id: i64,
    client_id: i64,
    membership: i64,
) -> laravel::Result<i64> {
    query!("UPDATE contacts SET contract_mandate_ended_on=NULL WHERE firm_id={firm.id} AND id={client_id}")
        .update()
        .await?;
    query!("UPDATE legal_cases SET status='closed',closed_on='2027-03-02' WHERE firm_id={firm.id} AND id={case_id}")
        .update()
        .await?;
    let closed_case_event = contract_event(
        firm,
        admin,
        case_id,
        agreement_id,
        client_id,
        membership,
        100_000,
        "2027-02-10",
    )
    .await?;
    case_fees::create_destaque_request(
        firm.id,
        case_id,
        agreement_id,
        closed_case_event,
        "RPV após encerramento",
        membership,
        admin.id,
    )
    .await
}
