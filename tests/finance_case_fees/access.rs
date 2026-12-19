use super::*;

struct ForeignFees {
    case_id: i64,
    agreement_id: i64,
    event_id: i64,
    split_id: i64,
}

struct ForeignTargets {
    member_id: i64,
    account_id: i64,
    config_id: i64,
    opponent_id: i64,
    agreement_id: i64,
    event_id: i64,
}

struct OwnFees {
    member_id: i64,
    agreement_id: i64,
    event_id: i64,
    title_id: i64,
    opposing_id: i64,
}

#[laravel::test]
async fn finance_access_hides_sealed_and_cross_firm_records_and_requires_finance_permission(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup().await?;
    let collaborator = user_by_email("colaborador@gammarogoncalves.com.br").await?;
    restrict_collaborator(firm.id, collaborator.id, "finance.view").await?;
    let sealed_id = sealed_case_id(firm.id, &admin, client_id, "Dossiê protegido").await?;
    app.get(format!("/erp/juridico/cases/{sealed_id}/honorarios"))
        .acting_as(&collaborator)
        .await
        .assert_status(404);

    let supervised = user_by_email("supervisionado@gammarogoncalves.com.br").await?;
    grant_permission(firm.id, supervised.id, "law.cases.view").await?;
    revoke_permission(firm.id, supervised.id, "finance.view").await?;
    app.get(format!("/erp/juridico/cases/{}/honorarios", legal_case.id))
        .acting_as(&supervised)
        .await
        .assert_status(403);

    let (foreign_firm, foreign_member) = foreign_membership(firm.id, admin.id, "foreign membership").await?;
    let foreign = foreign_fee_records(&admin, &foreign_firm, foreign_member).await?;
    assert_foreign_records_hidden(&app, &admin, legal_case.id, &foreign).await;
    assert_cross_firm_writes_rejected(&firm, &admin, foreign_member, &foreign).await?;
    Ok(())
}

async fn user_by_email(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

async fn restrict_collaborator(firm_id: i64, user_id: i64, finance_key: &str) -> laravel::Result<()> {
    grant_permission(firm_id, user_id, finance_key).await?;
    grant_permission(firm_id, user_id, "law.cases.view").await?;
    for key in ["law.cases.all.view", "law.cases.sealed.manage"] {
        revoke_permission(firm_id, user_id, key).await?;
    }
    Ok(())
}

async fn sealed_case_id(firm_id: i64, admin: &User, client_id: i64, title: &str) -> laravel::Result<i64> {
    let mut sealed_case =
        create!(LegalCase::factory() { firm_id: firm_id, contact_id: Some(client_id), title: title }).await?;
    sealed_case.seal(admin.id).await?;
    Ok(sealed_case.id)
}

async fn foreign_membership(own_firm_id: i64, admin_id: i64, label: &str) -> laravel::Result<(Firm, i64)> {
    let foreign_firm = Firm::factory().create().await?;
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id={own_firm_id} AND user_id={admin_id}")
        .scalar::<i64>()
        .await?
        .expect("admin profile");
    let foreign_member=query!("INSERT INTO firm_user(firm_id,user_id,profile_id,active,created_at,updated_at) VALUES({foreign_firm.id},{admin_id},{profile_id},true,now(),now()) RETURNING id")
        .scalar::<i64>().await?.expect(label);
    Ok((foreign_firm, foreign_member))
}

async fn foreign_fee_records(admin: &User, foreign_firm: &Firm, foreign_member: i64) -> laravel::Result<ForeignFees> {
    let foreign_client = create!(Contact::factory() { firm_id: foreign_firm.id, contact_type: "client", status: "active", name: "Cliente externo" }).await?;
    let foreign_case = create!(LegalCase::factory() { firm_id: foreign_firm.id, contact_id: Some(foreign_client.id), title: "Outro escritório" }).await?;
    let agreement_id = case_fees::create_agreement(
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
    let event_id = foreign_fee_event(
        admin,
        foreign_firm,
        foreign_case.id,
        foreign_client.id,
        agreement_id,
        foreign_member,
    )
    .await?;
    let split_id = foreign_split_agreement(admin, foreign_firm, foreign_member).await?;
    Ok(ForeignFees {
        case_id: foreign_case.id,
        agreement_id,
        event_id,
        split_id,
    })
}

async fn foreign_fee_event(
    admin: &User,
    foreign_firm: &Firm,
    case_id: i64,
    client_id: i64,
    agreement_id: i64,
    membership: i64,
) -> laravel::Result<i64> {
    case_fees::create_event(
        foreign_firm.id,
        case_fees::NewFeeEvent {
            case_id,
            agreement_id: Some(agreement_id),
            kind: "contratual",
            amount_cents: 10_000,
            recognition_on: "2027-02-01",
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

async fn foreign_split_agreement(admin: &User, foreign_firm: &Firm, foreign_member: i64) -> laravel::Result<i64> {
    case_fees::create_split_agreement(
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
    .await
}

async fn assert_foreign_records_hidden(app: &Application, admin: &User, legal_case_id: i64, foreign: &ForeignFees) {
    app.get(format!("/erp/juridico/cases/{}/honorarios", foreign.case_id))
        .acting_as(admin)
        .await
        .assert_status(404);
    app.get(format!(
        "/erp/juridico/cases/{legal_case_id}/honorarios/acordos/{}/historico",
        foreign.agreement_id
    ))
    .acting_as(admin)
    .await
    .assert_status(404);
    app.post(format!(
        "/erp/juridico/cases/{legal_case_id}/honorarios/eventos/{}/transicoes",
        foreign.event_id
    ))
    .acting_as(admin)
    .json(json!({"stage":"a_receber","transitioned_on":"2027-03-01","evidence_reference":""}))
    .await
    .assert_status(404);
}

async fn assert_cross_firm_writes_rejected(
    firm: &Firm,
    admin: &User,
    foreign_member: i64,
    foreign: &ForeignFees,
) -> laravel::Result<()> {
    assert!(case_fees::split_agreement(firm.id, foreign.split_id).await.is_err());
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
    let own_agreement = own_plain_agreement(&firm, &admin, legal_case.id, client_id, own_member).await?;
    let (own_event, own_title) = receivable_contract_fee(
        &firm,
        &admin,
        legal_case.id,
        client_id,
        10_000,
        "2027-03-01",
        "own fee title",
    )
    .await?;
    let own = OwnFees {
        member_id: own_member,
        agreement_id: own_agreement,
        event_id: own_event,
        title_id: own_title,
        opposing_id,
    };

    let (foreign_firm, foreign_member) = foreign_membership(firm.id, admin.id, "foreign member").await?;
    let foreign = foreign_targets(&admin, &foreign_firm, foreign_member).await?;
    assert_malformed_writes_hidden(&app, &admin, legal_case.id, &own, &foreign).await;

    let collaborator = user_by_email("colaborador@gammarogoncalves.com.br").await?;
    restrict_collaborator(firm.id, collaborator.id, "finance.manage").await?;
    let sealed_id = sealed_case_id(firm.id, &admin, client_id, "Dossiê sob sigilo").await?;
    app.post(format!("/erp/juridico/cases/{sealed_id}/honorarios/acordos"))
        .acting_as(&collaborator)
        .json(json!({}))
        .await
        .assert_status(404);
    Ok(())
}

async fn own_plain_agreement(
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
            amount_cents: Some(10_000),
            success_bps: None,
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: None,
            contract_reference_date: None,
            contract_filed_on: None,
            retention_clause: None,
            effective_on: "2027-01-01",
            membership_id: membership,
            actor_id: admin.id,
        },
    )
    .await
}

async fn foreign_targets(admin: &User, foreign_firm: &Firm, foreign_member: i64) -> laravel::Result<ForeignTargets> {
    let foreign_client = create!(Contact::factory() { firm_id:foreign_firm.id, contact_type:"client", status:"active", name:"Cliente externo" }).await?;
    let foreign_opponent = create!(Contact::factory() { firm_id:foreign_firm.id, contact_type:"lead", status:"active", name:"Parte externa" }).await?;
    let foreign_case = create!(LegalCase::factory() { firm_id:foreign_firm.id, contact_id:Some(foreign_client.id), title:"Caso externo" }).await?;
    let account_id = account(foreign_firm.id, admin).await?;
    let config_id = query!("INSERT INTO case_billing_configs(firm_id,legal_case_id) VALUES({foreign_firm.id},{foreign_case.id}) RETURNING id").scalar::<i64>().await?.expect("foreign billing config");
    let agreement_id =
        foreign_filed_agreement(admin, foreign_firm, foreign_case.id, foreign_client.id, foreign_member).await?;
    let event_id = event(
        foreign_firm.id,
        admin,
        foreign_case.id,
        Some(foreign_client.id),
        None,
        Some(foreign_member),
        "contratual",
        10_000,
    )
    .await?;
    Ok(ForeignTargets {
        member_id: foreign_member,
        account_id,
        config_id,
        opponent_id: foreign_opponent.id,
        agreement_id,
        event_id,
    })
}

async fn foreign_filed_agreement(
    admin: &User,
    foreign_firm: &Firm,
    case_id: i64,
    client_id: i64,
    membership: i64,
) -> laravel::Result<i64> {
    case_fees::create_agreement(
        foreign_firm.id,
        case_fees::NewAgreement {
            case_id,
            client_contact_id: Some(client_id),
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
            membership_id: membership,
            actor_id: admin.id,
        },
    )
    .await
}

async fn assert_malformed_writes_hidden(
    app: &Application,
    admin: &User,
    legal_case_id: i64,
    own: &OwnFees,
    foreign: &ForeignTargets,
) {
    app.post(format!("/erp/juridico/cases/{legal_case_id}/honorarios/acordos"))
        .acting_as(admin)
        .json(json!({"hourly_config_id":foreign.config_id,"effective_on":"malformed","fee_kind":"hora"}))
        .await
        .assert_status(404);
    app.post(format!("/erp/financeiro/titulos/{}/baixas", own.title_id))
        .acting_as(admin)
        .json(json!({"account_id":foreign.account_id,"principal_brl":"not money"}))
        .await
        .assert_status(404);
    app.post(format!("/erp/juridico/cases/{legal_case_id}/honorarios/eventos"))
        .acting_as(admin)
        .json(json!({"kind":"sucumbencia","amount_brl":"bad","opposing_contact_id":foreign.opponent_id,"responsible_membership_id":own.member_id})).await.assert_status(404);
    app.post(format!("/erp/juridico/cases/{legal_case_id}/honorarios/eventos"))
        .acting_as(admin)
        .json(json!({"kind":"sucumbencia","amount_brl":"bad","opposing_contact_id":own.opposing_id,"responsible_membership_id":foreign.member_id})).await.assert_status(404);
    app.post(format!("/erp/juridico/cases/{legal_case_id}/honorarios/destaques"))
        .acting_as(admin)
        .json(json!({"agreement_id":foreign.agreement_id,"event_id":own.event_id}))
        .await
        .assert_status(404);
    app.post(format!("/erp/juridico/cases/{legal_case_id}/honorarios/destaques"))
        .acting_as(admin)
        .json(json!({"agreement_id":own.agreement_id,"event_id":foreign.event_id}))
        .await
        .assert_status(404);
}
