use super::*;

#[laravel::test]
async fn finance_access_hides_sealed_and_cross_firm_records_and_requires_finance_permission(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup().await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    grant_permission(firm.id, collaborator.id, "finance.view").await?;
    grant_permission(firm.id, collaborator.id, "law.cases.view").await?;
    for key in ["law.cases.all.view", "law.cases.sealed.manage"] {
        revoke_permission(firm.id, collaborator.id, key).await?;
    }
    let mut sealed_case =
        create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(client_id), title: "Dossiê protegido" })
            .await?;
    sealed_case.seal(admin.id).await?;
    app.get(format!("/erp/juridico/cases/{}/honorarios", sealed_case.id))
        .acting_as(&collaborator)
        .await
        .assert_status(404);

    let supervised = User::query()
        .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    grant_permission(firm.id, supervised.id, "law.cases.view").await?;
    revoke_permission(firm.id, supervised.id, "finance.view").await?;
    app.get(format!("/erp/juridico/cases/{}/honorarios", legal_case.id))
        .acting_as(&supervised)
        .await
        .assert_status(403);

    let foreign_firm = Firm::factory().create().await?;
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .expect("admin profile");
    let foreign_member=query!("INSERT INTO firm_user(firm_id,user_id,profile_id,active,created_at,updated_at) VALUES({foreign_firm.id},{admin.id},{profile_id},true,now(),now()) RETURNING id")
        .scalar::<i64>().await?.expect("foreign membership");
    let foreign_client=create!(Contact::factory() { firm_id: foreign_firm.id, contact_type: "client", status: "active", name: "Cliente externo" }).await?;
    let foreign_case=create!(LegalCase::factory() { firm_id: foreign_firm.id, contact_id: Some(foreign_client.id), title: "Outro escritório" }).await?;
    let foreign_agreement = case_fees::create_agreement(
        foreign_firm.id,
        case_fees::NewAgreement {
            case_id: foreign_case.id,
            client_contact_id: Some(foreign_client.id),
            fee_kind: "contratual_fixo",
            amount_cents: Some(10_000),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: None,
            contract_reference_date: None,
            contract_filed_on: None,
            retention_clause: None,
            effective_on: "2027-01-01",
            membership_id: foreign_member,
            actor_id: admin.id,
        },
    )
    .await?;
    let foreign_event = case_fees::create_event(
        foreign_firm.id,
        case_fees::NewFeeEvent {
            case_id: foreign_case.id,
            agreement_id: Some(foreign_agreement),
            kind: "contratual",
            amount_cents: 10_000,
            recognition_on: "2027-02-01",
            client_contact_id: Some(foreign_client.id),
            opposing_contact_id: None,
            responsible_membership_id: Some(foreign_member),
            evidence_reference: None,
            membership_id: foreign_member,
            actor_id: admin.id,
        },
    )
    .await?;
    let foreign_split = case_fees::create_split_agreement(
        foreign_firm.id,
        case_fees::NewSplitAgreement {
            member_id: foreign_member,
            firm_bps: 7_000,
            lawyer_bps: 3_000,
            signed_reference: "Acordo em outro escritório",
            valid_from: "2027-01-01",
            valid_until: None,
            membership_id: foreign_member,
            actor_id: admin.id,
        },
    )
    .await?;
    app.get(format!("/erp/juridico/cases/{}/honorarios", foreign_case.id))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.get(format!(
        "/erp/juridico/cases/{}/honorarios/acordos/{foreign_agreement}/historico",
        legal_case.id
    ))
    .acting_as(&admin)
    .await
    .assert_status(404);
    app.post(format!(
        "/erp/juridico/cases/{}/honorarios/eventos/{foreign_event}/transicoes",
        legal_case.id
    ))
    .acting_as(&admin)
    .json(json!({"stage":"a_receber","transitioned_on":"2027-03-01","evidence_reference":""}))
    .await
    .assert_status(404);
    assert!(case_fees::split_agreement(firm.id, foreign_split).await.is_err());
    assert!(
        case_fees::update_member_vinculo(firm.id, foreign_member, "socio", admin.id)
            .await
            .is_err()
    );
    assert!(
        case_fees::create_split_agreement(
            firm.id,
            case_fees::NewSplitAgreement {
                member_id: foreign_member,
                firm_bps: 7_000,
                lawyer_bps: 3_000,
                signed_reference: "Acordo externo",
                valid_from: "2027-01-01",
                valid_until: None,
                membership_id: member(firm.id, admin.id).await?,
                actor_id: admin.id,
            }
        )
        .await
        .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn malformed_cross_firm_targets_and_sealed_writes_are_hidden(app: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, opposing_id) = setup().await?;
    let own_member = member(firm.id, admin.id).await?;
    let own_agreement = case_fees::create_agreement(
        firm.id,
        case_fees::NewAgreement {
            case_id: legal_case.id,
            client_contact_id: Some(client_id),
            fee_kind: "contratual_fixo",
            amount_cents: Some(10_000),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: None,
            contract_reference_date: None,
            contract_filed_on: None,
            retention_clause: None,
            effective_on: "2027-01-01",
            membership_id: own_member,
            actor_id: admin.id,
        },
    )
    .await?;
    let own_event = event(
        firm.id,
        &admin,
        legal_case.id,
        Some(client_id),
        None,
        None,
        "contratual",
        10_000,
    )
    .await?;
    receive_on(firm.id, &admin, own_event, "2027-03-01").await?;
    let own_title =
        query!("SELECT finance_title_id FROM case_fee_event_titles WHERE firm_id={firm.id} AND event_id={own_event}")
            .scalar::<i64>()
            .await?
            .expect("own fee title");

    let foreign_firm = Firm::factory().create().await?;
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .expect("admin profile");
    let foreign_member = query!("INSERT INTO firm_user(firm_id,user_id,profile_id,active,created_at,updated_at) VALUES({foreign_firm.id},{admin.id},{profile_id},true,now(),now()) RETURNING id")
        .scalar::<i64>().await?.expect("foreign member");
    let foreign_client = create!(Contact::factory() { firm_id:foreign_firm.id, contact_type:"client", status:"active", name:"Cliente externo" }).await?;
    let foreign_opponent = create!(Contact::factory() { firm_id:foreign_firm.id, contact_type:"lead", status:"active", name:"Parte externa" }).await?;
    let foreign_case = create!(LegalCase::factory() { firm_id:foreign_firm.id, contact_id:Some(foreign_client.id), title:"Caso externo" }).await?;
    let foreign_account = account(foreign_firm.id, &admin).await?;
    let foreign_config = query!("INSERT INTO case_billing_configs(firm_id,legal_case_id) VALUES({foreign_firm.id},{foreign_case.id}) RETURNING id").scalar::<i64>().await?.expect("foreign billing config");
    let foreign_agreement = case_fees::create_agreement(
        foreign_firm.id,
        case_fees::NewAgreement {
            case_id: foreign_case.id,
            client_contact_id: Some(foreign_client.id),
            fee_kind: "contratual_fixo",
            amount_cents: Some(10_000),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: Some("Contrato externo"),
            contract_reference_date: Some("2027-01-01"),
            contract_filed_on: Some("2027-01-02"),
            retention_clause: None,
            effective_on: "2027-01-01",
            membership_id: foreign_member,
            actor_id: admin.id,
        },
    )
    .await?;
    let foreign_event = event(
        foreign_firm.id,
        &admin,
        foreign_case.id,
        Some(foreign_client.id),
        None,
        Some(foreign_member),
        "contratual",
        10_000,
    )
    .await?;

    app.post(format!("/erp/juridico/cases/{}/honorarios/acordos", legal_case.id))
        .acting_as(&admin)
        .json(json!({"hourly_config_id":foreign_config,"effective_on":"malformed","fee_kind":"hora"}))
        .await
        .assert_status(404);
    app.post(format!("/erp/financeiro/titulos/{own_title}/baixas"))
        .acting_as(&admin)
        .json(json!({"account_id":foreign_account,"principal_brl":"not money"}))
        .await
        .assert_status(404);
    app.post(format!("/erp/juridico/cases/{}/honorarios/eventos", legal_case.id)).acting_as(&admin)
        .json(json!({"kind":"sucumbencia","amount_brl":"bad","opposing_contact_id":foreign_opponent.id,"responsible_membership_id":own_member})).await.assert_status(404);
    app.post(format!("/erp/juridico/cases/{}/honorarios/eventos", legal_case.id)).acting_as(&admin)
        .json(json!({"kind":"sucumbencia","amount_brl":"bad","opposing_contact_id":opposing_id,"responsible_membership_id":foreign_member})).await.assert_status(404);
    app.post(format!("/erp/juridico/cases/{}/honorarios/destaques", legal_case.id))
        .acting_as(&admin)
        .json(json!({"agreement_id":foreign_agreement,"event_id":own_event}))
        .await
        .assert_status(404);
    app.post(format!("/erp/juridico/cases/{}/honorarios/destaques", legal_case.id))
        .acting_as(&admin)
        .json(json!({"agreement_id":own_agreement,"event_id":foreign_event}))
        .await
        .assert_status(404);

    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    grant_permission(firm.id, collaborator.id, "finance.manage").await?;
    grant_permission(firm.id, collaborator.id, "law.cases.view").await?;
    for key in ["law.cases.all.view", "law.cases.sealed.manage"] {
        revoke_permission(firm.id, collaborator.id, key).await?;
    }
    let mut sealed_case =
        create!(LegalCase::factory() { firm_id:firm.id, contact_id:Some(client_id), title:"Dossiê sob sigilo" })
            .await?;
    sealed_case.seal(admin.id).await?;
    app.post(format!("/erp/juridico/cases/{}/honorarios/acordos", sealed_case.id))
        .acting_as(&collaborator)
        .json(json!({}))
        .await
        .assert_status(404);
    Ok(())
}
