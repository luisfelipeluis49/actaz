use super::*;

struct FeeChargeRefs {
    fake: payments::FakeProvider,
    provider_id: String,
    public_id: String,
    token: String,
}

#[laravel::test]
async fn concurrent_receivable_transition_creates_one_title_transition_and_audit(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, legal_case, _, opposing_id) = setup().await?;
    let membership_id = member(firm.id, admin.id).await?;
    let event_id = event(
        firm.id,
        &admin,
        legal_case.id,
        None,
        Some(opposing_id),
        Some(membership_id),
        "sucumbencia",
        120_000,
    )
    .await?;
    assert_concurrent_transitions_single_winner(&firm, &admin, membership_id, event_id).await
}

async fn assert_concurrent_transitions_single_winner(
    firm: &Firm,
    admin: &User,
    membership_id: i64,
    event_id: i64,
) -> laravel::Result<()> {
    let (first, second) = tokio::join!(
        case_fees::transition_event(
            firm.id,
            event_id,
            "a_receber",
            "2027-03-01",
            "Liquidação",
            None,
            membership_id,
            admin.id
        ),
        case_fees::transition_event(
            firm.id,
            event_id,
            "a_receber",
            "2027-03-01",
            "Liquidação",
            None,
            membership_id,
            admin.id
        ),
    );
    assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);
    assert_transition_recorded_once(firm, event_id).await
}

async fn assert_transition_recorded_once(firm: &Firm, event_id: i64) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT count(*) FROM case_fee_event_titles WHERE firm_id={firm.id} AND event_id={event_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(query!("SELECT count(*) FROM case_fee_event_transitions WHERE firm_id={firm.id} AND event_id={event_id} AND to_stage='a_receber'").scalar::<i64>().await?, Some(1));
    assert_eq!(query!("SELECT count(*) FROM activity_log WHERE firm_id={firm.id} AND subject_type='CaseFeeEvent' AND subject_id={event_id} AND action='finance.case_fee_event.transitioned'").scalar::<i64>().await?, Some(1));
    Ok(())
}

#[laravel::test]
async fn provider_settlement_uses_lifecycle_and_blocks_generic_undo(_: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup().await?;
    let account_id = account(firm.id, &admin).await?;
    let membership_id = member(firm.id, admin.id).await?;
    payments::save_payer_document(firm.id, client_id, "cpf", "529.982.247-25", membership_id, admin.id).await?;
    let event_id = event(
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
    receive_on(firm.id, &admin, event_id, "2027-03-01").await?;
    let title_id = fee_title_id(firm.id, event_id, "fee title").await?;
    let refs = issue_fee_charge(&firm, &admin, account_id, membership_id, title_id).await?;
    let FeeChargeRefs {
        fake,
        provider_id,
        public_id,
        token,
    } = refs;
    mark_fake_charge_received(&fake, &provider_id);
    let connection = payments::authenticate_webhook(&public_id, token.as_str()).await?;
    payments::receive_webhook(&connection, json!({"id":"evt-case-fee-received","event":"PAYMENT_RECEIVED","payment":{"id":provider_id,"value":100.00,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_fee_realized(&firm, legal_case.id, event_id, title_id).await?;
    let settlement_id = query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?.expect("provider settlement");
    assert!(
        finance::undo_title_settlement(firm.id, settlement_id, membership_id, admin.id, "2027-03-11")
            .await
            .is_err()
    );
    assert_stage(&firm, legal_case.id, event_id, "receita_realizada", "fee event").await?;
    assert!(!event_ledger(firm.id, event_id).await?.is_empty());
    assert_cancel_after_realization_blocked(&firm, &admin, membership_id, event_id).await
}

async fn connect_fee_provider(
    firm: &Firm,
    admin: &User,
    account_id: i64,
    membership_id: i64,
) -> laravel::Result<(i64, String)> {
    let (connection_id, reveal_id) = payments::create_connection(
        firm.id,
        "asaas",
        "producao",
        payments::Credentials {
            api_key: "case-fee-test-key".into(),
            environment: "producao".into(),
        },
        account_id,
        membership_id,
        admin.id,
    )
    .await?;
    let (token, _) = payments::consume_secret_reveal(firm.id, admin.id, &reveal_id).await?;
    Ok((connection_id, token))
}

async fn issue_fee_charge(
    firm: &Firm,
    admin: &User,
    account_id: i64,
    membership_id: i64,
    title_id: i64,
) -> laravel::Result<FeeChargeRefs> {
    let (connection_id, token) = connect_fee_provider(firm, admin, account_id, membership_id).await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-03-10", &fake, admin.id).await?;
    let provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .expect("provider charge");
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .expect("provider connection");
    Ok(FeeChargeRefs {
        fake,
        provider_id,
        public_id,
        token,
    })
}

fn mark_fake_charge_received(fake: &payments::FakeProvider, provider_id: &str) {
    let mut charges = fake.charges.lock().unwrap();
    let charge = charges
        .iter_mut()
        .find(|charge| charge.id == provider_id)
        .expect("fake charge");
    charge.status = "RECEIVED".into();
    charge.net_cents = Some(9_900);
    charge.payment_id = Some("provider-payment-fee-event".into());
    charge.paid_on = Some("2027-03-10".into());
}

async fn assert_fee_realized(firm: &Firm, case_id: i64, event_id: i64, title_id: i64) -> laravel::Result<()> {
    assert_stage(firm, case_id, event_id, "receita_realizada", "fee event").await?;
    assert_eq!(query!("SELECT count(*) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(1));
    assert_eq!(query!("SELECT count(*) FROM activity_log WHERE firm_id={firm.id} AND action='finance.case_fee_event.realized' AND subject_id={event_id}").scalar::<i64>().await?, Some(1));
    Ok(())
}

async fn assert_cancel_after_realization_blocked(
    firm: &Firm,
    admin: &User,
    membership_id: i64,
    event_id: i64,
) -> laravel::Result<()> {
    assert!(
        case_fees::transition_event(
            firm.id,
            event_id,
            "cancelado",
            "2027-03-12",
            "Cancelamento",
            Some("Tentar cancelar após realização"),
            membership_id,
            admin.id,
        )
        .await
        .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn fee_event_stages_are_forward_only_and_cancellation_keeps_reason_encrypted(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup().await?;
    let account_id = account(firm.id, &admin).await?;
    let membership_id = member(firm.id, admin.id).await?;
    let (cancellation, title_id) = receivable_contract_fee(
        &firm,
        &admin,
        legal_case.id,
        client_id,
        35_000,
        "2027-03-01",
        "fee title",
    )
    .await?;
    assert_title_cancel_blocked(&app, &firm, &admin, title_id).await?;
    let way = format!("/erp/juridico/cases/{}/honorarios", legal_case.id);
    let expected = json!({"title_id":title_id,"source":"honorario","href":way});
    assert_page_points_to(&app, &admin, &expected).await;
    assert_cancellation_reason_encrypted(&firm, &admin, membership_id, cancellation, title_id).await?;

    let (realized, realized_title) =
        realize_contract_fee(&firm, &admin, legal_case.id, client_id, account_id, membership_id).await?;
    assert_stage(&firm, legal_case.id, realized, "receita_realizada", "fee event").await?;
    assert_realized_cannot_go_back(&firm, &admin, membership_id, realized).await?;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={realized_title}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("quitado")
    );
    Ok(())
}

async fn realize_contract_fee(
    firm: &Firm,
    admin: &User,
    case_id: i64,
    client_id: i64,
    account_id: i64,
    membership_id: i64,
) -> laravel::Result<(i64, i64)> {
    let (realized, realized_title) = receivable_contract_fee(
        firm,
        admin,
        case_id,
        client_id,
        50_000,
        "2027-03-03",
        "realization title",
    )
    .await?;
    settle_full(
        firm.id,
        admin,
        account_id,
        membership_id,
        realized_title,
        50_000,
        "2027-03-04",
    )
    .await?;
    Ok((realized, realized_title))
}

/// The page of titles says where the title is cancelled (#519).
async fn assert_page_points_to(app: &Application, actor: &User, expected: &serde_json::Value) {
    let page = app
        .get("/erp/financeiro/titulos?kind=receber")
        .acting_as(actor)
        .await
        .assert_ok()
        .assert_inertia();
    let linked = page.prop("linked_titles").unwrap().as_array().unwrap();
    assert!(linked.contains(expected), "{linked:?}");
}

async fn assert_title_cancel_blocked(
    app: &Application,
    firm: &Firm,
    admin: &User,
    title_id: i64,
) -> laravel::Result<()> {
    app.post(format!("/erp/financeiro/titulos/{title_id}/cancelamentos"))
        .acting_as(admin)
        .json(json!({"reason":"texto livre para cancelar"}))
        .await
        .assert_status(422);
    assert!(
        finance::cancel_title(firm.id, title_id, "texto privado de cancelamento", admin.id)
            .await
            .is_err()
    );
    Ok(())
}

async fn assert_cancellation_reason_encrypted(
    firm: &Firm,
    admin: &User,
    membership_id: i64,
    cancellation: i64,
    title_id: i64,
) -> laravel::Result<()> {
    case_fees::transition_event(
        firm.id,
        cancellation,
        "cancelado",
        "2027-03-02",
        "Cancelamento",
        Some("Motivo sigiloso do cliente"),
        membership_id,
        admin.id,
    )
    .await?;
    assert_eq!(
        query!("SELECT cancellation_reason_encrypted FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .map(|value| value.as_str().to_owned())
            .as_deref(),
        Some(format!("Cancelado via evento de honorários #{cancellation}").as_str())
    );
    let encrypted_reason =
        query!("SELECT cancel_reason_encrypted FROM case_fee_events WHERE firm_id={firm.id} AND id={cancellation}")
            .scalar::<Encrypted<String>>()
            .await?
            .expect("encrypted event reason");
    assert_eq!(encrypted_reason.as_str(), "Motivo sigiloso do cliente");
    Ok(())
}

async fn assert_realized_cannot_go_back(
    firm: &Firm,
    admin: &User,
    membership_id: i64,
    realized: i64,
) -> laravel::Result<()> {
    assert!(
        case_fees::transition_event(
            firm.id,
            realized,
            "a_receber",
            "2027-03-05",
            "Volta",
            None,
            membership_id,
            admin.id
        )
        .await
        .is_err()
    );
    assert!(
        case_fees::transition_event(
            firm.id,
            realized,
            "cancelado",
            "2027-03-05",
            "Cancelamento",
            Some("Não permitido"),
            membership_id,
            admin.id
        )
        .await
        .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn split_agreement_validity_includes_both_boundaries(app: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, _, opposing_id) = setup().await?;
    let membership_id = member(firm.id, admin.id).await?;
    set_vinculo(firm.id, membership_id, "empregado").await?;
    app.post("/erp/financeiro/honorarios-sucumbencia/rateios")
        .acting_as(&admin)
        .json(json!({"member_id":membership_id,"firm_bps":7000,"lawyer_bps":3000,"signed_reference":"Acordo inválido","valid_from":"2027-03-01","valid_until":"2027-02-28"}))
        .await
        .assert_status(422);
    create_bounded_agreement(&firm, &admin, membership_id).await?;
    let before = boundary_event(&firm, &admin, legal_case.id, opposing_id, membership_id, "2027-02-28").await?;
    let on_start = boundary_event(&firm, &admin, legal_case.id, opposing_id, membership_id, "2027-03-01").await?;
    let on_end = boundary_event(&firm, &admin, legal_case.id, opposing_id, membership_id, "2027-03-31").await?;
    let after = boundary_event(&firm, &admin, legal_case.id, opposing_id, membership_id, "2027-04-01").await?;
    for event_id in [before, after] {
        assert_sole_pending_title(firm.id, event_id).await?;
    }
    for event_id in [on_start, on_end] {
        assert_two_titles(firm.id, event_id).await?;
    }
    Ok(())
}

async fn create_bounded_agreement(firm: &Firm, admin: &User, membership_id: i64) -> laravel::Result<()> {
    case_fees::create_split_agreement(
        firm.id,
        case_fees::NewSplitAgreement {
            member_id: membership_id,
            firm_bps: 7_000,
            lawyer_bps: 3_000,
            signed_reference: "Acordo com vigência delimitada",
            valid_from: "2027-03-01",
            valid_until: Some("2027-03-31"),
            membership_id,
            actor_id: admin.id,
        },
    )
    .await?;
    Ok(())
}

async fn boundary_event(
    firm: &Firm,
    admin: &User,
    case_id: i64,
    opposing_id: i64,
    membership_id: i64,
    received_on: &str,
) -> laravel::Result<i64> {
    let event_id = event(
        firm.id,
        admin,
        case_id,
        None,
        Some(opposing_id),
        Some(membership_id),
        "sucumbencia",
        20_000,
    )
    .await?;
    receive_on(firm.id, admin, event_id, received_on).await?;
    Ok(event_id)
}

async fn assert_sole_pending_title(firm_id: i64, event_id: i64) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT count(*) FROM case_fee_event_titles WHERE firm_id={firm_id} AND event_id={event_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(
        query!("SELECT category_code FROM case_fee_event_titles WHERE firm_id={firm_id} AND event_id={event_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("sucumbencia_pendente_rateio")
    );
    Ok(())
}

async fn assert_two_titles(firm_id: i64, event_id: i64) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT count(*) FROM case_fee_event_titles WHERE firm_id={firm_id} AND event_id={event_id}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    Ok(())
}
