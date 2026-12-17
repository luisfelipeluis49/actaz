use super::*;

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
    let title_id =
        query!("SELECT finance_title_id FROM case_fee_event_titles WHERE firm_id={firm.id} AND event_id={event_id}")
            .scalar::<i64>()
            .await?
            .expect("fee title");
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
    {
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
    let connection = payments::authenticate_webhook(&public_id, token.as_str()).await?;
    payments::receive_webhook(&connection, json!({"id":"evt-case-fee-received","event":"PAYMENT_RECEIVED","payment":{"id":provider_id,"value":100.00,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    let fee_event = case_fees::events(firm.id, legal_case.id)
        .await?
        .into_iter()
        .find(|item| item.id == event_id)
        .expect("fee event");
    assert_eq!(fee_event.stage, "receita_realizada");
    assert_eq!(query!("SELECT count(*) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(1));
    assert_eq!(query!("SELECT count(*) FROM activity_log WHERE firm_id={firm.id} AND action='finance.case_fee_event.realized' AND subject_id={event_id}").scalar::<i64>().await?, Some(1));
    let settlement_id = query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?.expect("provider settlement");
    assert!(
        finance::undo_title_settlement(firm.id, settlement_id, membership_id, admin.id, "2027-03-11")
            .await
            .is_err()
    );
    assert_eq!(
        case_fees::events(firm.id, legal_case.id)
            .await?
            .into_iter()
            .find(|item| item.id == event_id)
            .unwrap()
            .stage,
        "receita_realizada"
    );
    assert!(!event_ledger(firm.id, event_id).await?.is_empty());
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
    let cancellation = event(
        firm.id,
        &admin,
        legal_case.id,
        Some(client_id),
        None,
        None,
        "contratual",
        35_000,
    )
    .await?;
    receive_on(firm.id, &admin, cancellation, "2027-03-01").await?;
    let title_id = query!(
        "SELECT finance_title_id FROM case_fee_event_titles WHERE firm_id={firm.id} AND event_id={cancellation}"
    )
    .scalar::<i64>()
    .await?
    .expect("fee title");
    app.post(format!("/erp/financeiro/titulos/{title_id}/cancelamentos"))
        .acting_as(&admin)
        .json(json!({"reason":"texto livre para cancelar"}))
        .await
        .assert_status(422);
    assert!(
        finance::cancel_title(firm.id, title_id, "texto privado de cancelamento", admin.id)
            .await
            .is_err()
    );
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

    let realized = event(
        firm.id,
        &admin,
        legal_case.id,
        Some(client_id),
        None,
        None,
        "contratual",
        50_000,
    )
    .await?;
    receive_on(firm.id, &admin, realized, "2027-03-03").await?;
    let realized_title =
        query!("SELECT finance_title_id FROM case_fee_event_titles WHERE firm_id={firm.id} AND event_id={realized}")
            .scalar::<i64>()
            .await?
            .expect("realization title");
    finance::settle_title(
        firm.id,
        realized_title,
        finance::NewSettlement {
            account_id,
            principal_cents: 50_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-04",
            created_by: membership_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        case_fees::events(firm.id, legal_case.id)
            .await?
            .into_iter()
            .find(|item| item.id == realized)
            .unwrap()
            .stage,
        "receita_realizada"
    );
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
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={realized_title}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("quitado")
    );
    Ok(())
}

#[laravel::test]
async fn split_agreement_validity_includes_both_boundaries(app: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, _, opposing_id) = setup().await?;
    let membership_id = member(firm.id, admin.id).await?;
    query!("UPDATE firm_user SET vinculo='empregado' WHERE firm_id={firm.id} AND id={membership_id}")
        .update()
        .await?;
    app.post("/erp/financeiro/honorarios-sucumbencia/rateios").acting_as(&admin)
        .json(json!({"member_id":membership_id,"firm_bps":7000,"lawyer_bps":3000,"signed_reference":"Acordo inválido","valid_from":"2027-03-01","valid_until":"2027-02-28"}))
        .await.assert_status(422);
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
    let before = event(
        firm.id,
        &admin,
        legal_case.id,
        None,
        Some(opposing_id),
        Some(membership_id),
        "sucumbencia",
        20_000,
    )
    .await?;
    receive_on(firm.id, &admin, before, "2027-02-28").await?;
    let on_start = event(
        firm.id,
        &admin,
        legal_case.id,
        None,
        Some(opposing_id),
        Some(membership_id),
        "sucumbencia",
        20_000,
    )
    .await?;
    receive_on(firm.id, &admin, on_start, "2027-03-01").await?;
    let on_end = event(
        firm.id,
        &admin,
        legal_case.id,
        None,
        Some(opposing_id),
        Some(membership_id),
        "sucumbencia",
        20_000,
    )
    .await?;
    receive_on(firm.id, &admin, on_end, "2027-03-31").await?;
    let after = event(
        firm.id,
        &admin,
        legal_case.id,
        None,
        Some(opposing_id),
        Some(membership_id),
        "sucumbencia",
        20_000,
    )
    .await?;
    receive_on(firm.id, &admin, after, "2027-04-01").await?;
    for event_id in [before, after] {
        assert_eq!(
            query!("SELECT count(*) FROM case_fee_event_titles WHERE firm_id={firm.id} AND event_id={event_id}")
                .scalar::<i64>()
                .await?,
            Some(1)
        );
        assert_eq!(
            query!("SELECT category_code FROM case_fee_event_titles WHERE firm_id={firm.id} AND event_id={event_id}")
                .scalar::<String>()
                .await?
                .as_deref(),
            Some("sucumbencia_pendente_rateio")
        );
    }
    for event_id in [on_start, on_end] {
        assert_eq!(
            query!("SELECT count(*) FROM case_fee_event_titles WHERE firm_id={firm.id} AND event_id={event_id}")
                .scalar::<i64>()
                .await?,
            Some(2)
        );
    }
    Ok(())
}
