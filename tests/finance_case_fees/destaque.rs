use super::*;

#[laravel::test]
async fn destaque_requires_written_filed_agreement_and_warns_after_issuance(_: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup().await?;
    let membership_id = member(firm.id, admin.id).await?;
    let no_contract = case_fees::create_agreement(
        firm.id,
        case_fees::NewAgreement {
            case_id: legal_case.id,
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
            membership_id,
            actor_id: admin.id,
        },
    )
    .await?;
    let event_without_contract = case_fees::create_event(
        firm.id,
        case_fees::NewFeeEvent {
            case_id: legal_case.id,
            agreement_id: Some(no_contract),
            kind: "contratual",
            amount_cents: 50_000,
            recognition_on: "2027-02-01",
            client_contact_id: Some(client_id),
            opposing_contact_id: None,
            responsible_membership_id: Some(membership_id),
            evidence_reference: None,
            membership_id,
            actor_id: admin.id,
        },
    )
    .await?;
    let draft_without_contract = case_fees::create_destaque_request(
        firm.id,
        legal_case.id,
        no_contract,
        event_without_contract,
        "RPV 1",
        membership_id,
        admin.id,
    )
    .await?;
    assert!(
        case_fees::ready_destaque_request(firm.id, draft_without_contract, false, admin.id)
            .await
            .is_err()
    );

    let signed = case_fees::create_agreement(
        firm.id,
        case_fees::NewAgreement {
            case_id: legal_case.id,
            client_contact_id: Some(client_id),
            fee_kind: "contratual_fixo",
            amount_cents: Some(100_000),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: Some("Contrato assinado 2"),
            contract_reference_date: Some("2027-01-10"),
            contract_filed_on: Some("2027-01-12"),
            retention_clause: None,
            effective_on: "2027-01-10",
            membership_id,
            actor_id: admin.id,
        },
    )
    .await?;
    let event_id = case_fees::create_event(
        firm.id,
        case_fees::NewFeeEvent {
            case_id: legal_case.id,
            agreement_id: Some(signed),
            kind: "contratual",
            amount_cents: 100_000,
            recognition_on: "2027-02-01",
            client_contact_id: Some(client_id),
            opposing_contact_id: None,
            responsible_membership_id: Some(membership_id),
            evidence_reference: None,
            membership_id,
            actor_id: admin.id,
        },
    )
    .await?;
    query!("UPDATE contacts SET contract_mandate_ended_on='2027-02-15' WHERE firm_id={firm.id} AND id={client_id}")
        .update()
        .await?;
    let request_id = case_fees::create_destaque_request(
        firm.id,
        legal_case.id,
        signed,
        event_id,
        "Precatório 2",
        membership_id,
        admin.id,
    )
    .await?;
    assert!(
        case_fees::ready_destaque_request(firm.id, request_id, false, admin.id)
            .await
            .is_err()
    );
    advance(firm.id, &admin, event_id, "a_receber", None).await?;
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
    let agreement_id = case_fees::create_agreement(
        firm.id,
        case_fees::NewAgreement {
            case_id: legal_case.id,
            client_contact_id: Some(client_id),
            fee_kind: "contratual_fixo",
            amount_cents: Some(100_000),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: Some("Contrato assinado"),
            contract_reference_date: Some("2027-01-10"),
            contract_filed_on: Some("2027-01-12"),
            retention_clause: None,
            effective_on: "2027-01-10",
            membership_id,
            actor_id: admin.id,
        },
    )
    .await?;
    let event_id = case_fees::create_event(
        firm.id,
        case_fees::NewFeeEvent {
            case_id: legal_case.id,
            agreement_id: Some(agreement_id),
            kind: "contratual",
            amount_cents: 100_000,
            recognition_on: "2027-02-01",
            client_contact_id: Some(client_id),
            opposing_contact_id: None,
            responsible_membership_id: Some(membership_id),
            evidence_reference: None,
            membership_id,
            actor_id: admin.id,
        },
    )
    .await?;
    let request_id = case_fees::create_destaque_request(
        firm.id,
        legal_case.id,
        agreement_id,
        event_id,
        "RPV 2027-02",
        membership_id,
        admin.id,
    )
    .await?;
    query!("UPDATE contacts SET contract_mandate_ended_on='2027-02-15' WHERE firm_id={firm.id} AND id={client_id}")
        .update()
        .await?;
    app.post(format!(
        "/erp/juridico/cases/{}/honorarios/destaques/{request_id}/pronto",
        legal_case.id
    ))
    .acting_as(&admin)
    .json(json!({}))
    .await
    .assert_status(422);
    app.post(format!(
        "/erp/juridico/cases/{}/honorarios/destaques/{request_id}/pronto",
        legal_case.id
    ))
    .acting_as(&admin)
    .json(json!({"confirm_ended_mandate":true}))
    .await
    .assert_redirect();

    receive_on(firm.id, &admin, event_id, "2027-03-01").await?;
    app.post(format!(
        "/erp/juridico/cases/{}/honorarios/destaques/{request_id}/protocolo",
        legal_case.id
    ))
    .acting_as(&admin)
    .json(json!({"confirm_ended_mandate":true}))
    .await
    .assert_status(422);
    app.post(format!(
        "/erp/juridico/cases/{}/honorarios/destaques/{request_id}/protocolo",
        legal_case.id
    ))
    .acting_as(&admin)
    .json(json!({"confirm_ended_mandate":true,"confirm_issuance_already_recorded":true}))
    .await
    .assert_redirect();
    let confirmed = query!("SELECT ended_mandate_confirmed,issuance_already_recorded_confirmed FROM case_fee_destaque_requests WHERE firm_id={firm.id} AND id={request_id}")
        .select_one_as::<(bool,bool)>().await?.expect("destaque confirmations");
    assert_eq!(confirmed, (true, true));
    assert_eq!(
        query!("SELECT status FROM legal_cases WHERE firm_id={firm.id} AND id={legal_case.id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("active")
    );

    query!("UPDATE contacts SET contract_mandate_ended_on=NULL WHERE firm_id={firm.id} AND id={client_id}")
        .update()
        .await?;
    query!(
        "UPDATE legal_cases SET status='closed',closed_on='2027-03-02' WHERE firm_id={firm.id} AND id={legal_case.id}"
    )
    .update()
    .await?;
    let closed_case_event = case_fees::create_event(
        firm.id,
        case_fees::NewFeeEvent {
            case_id: legal_case.id,
            agreement_id: Some(agreement_id),
            kind: "contratual",
            amount_cents: 100_000,
            recognition_on: "2027-02-10",
            client_contact_id: Some(client_id),
            opposing_contact_id: None,
            responsible_membership_id: Some(membership_id),
            evidence_reference: None,
            membership_id,
            actor_id: admin.id,
        },
    )
    .await?;
    let closed_case_request = case_fees::create_destaque_request(
        firm.id,
        legal_case.id,
        agreement_id,
        closed_case_event,
        "RPV após encerramento",
        membership_id,
        admin.id,
    )
    .await?;
    app.post(format!(
        "/erp/juridico/cases/{}/honorarios/destaques/{closed_case_request}/pronto",
        legal_case.id
    ))
    .acting_as(&admin)
    .json(json!({}))
    .await
    .assert_status(422);
    app.post(format!(
        "/erp/juridico/cases/{}/honorarios/destaques/{closed_case_request}/pronto",
        legal_case.id
    ))
    .acting_as(&admin)
    .json(json!({"confirm_ended_mandate":true}))
    .await
    .assert_redirect();
    Ok(())
}
