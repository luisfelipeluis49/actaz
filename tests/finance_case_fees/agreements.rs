use super::*;

#[laravel::test]
async fn agreement_versions_are_append_only_and_retention_is_decryptable(_: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup().await?;
    let membership_id = member(firm.id, admin.id).await?;
    let first = case_fees::create_agreement(
        firm.id,
        contract_v1_input(legal_case.id, client_id, membership_id, admin.id),
    )
    .await?;
    let second = case_fees::create_agreement(
        firm.id,
        additive_v2_input(legal_case.id, client_id, membership_id, admin.id),
    )
    .await?;
    assert_version_history(&firm, legal_case.id, first, second).await?;
    assert_first_version_encrypted(&firm, first).await?;
    Ok(())
}

pub(super) fn contract_v1_input(
    case_id: i64,
    client_id: i64,
    membership_id: i64,
    actor_id: i64,
) -> case_fees::NewAgreement<'static> {
    case_fees::NewAgreement {
        case_id,
        client_contact_id: Some(client_id),
        fee_kind: "contratual_fixo",
        amount_cents: Some(250_000),
        success_bps: None,
        minimum_cents: None,
        hourly_config_id: None,
        contract_reference: Some("Contrato 2027-01"),
        contract_reference_date: Some("2027-01-10"),
        contract_filed_on: Some("2027-01-15"),
        retention_clause: Some("Retenção até R$ 1.000,00"),
        effective_on: "2027-01-10",
        previous_fee: case_fees::PreviousFee {
            adds: Some(false),
            replaced: &[],
        },
        membership_id,
        actor_id,
    }
}

fn additive_v2_input(
    case_id: i64,
    client_id: i64,
    membership_id: i64,
    actor_id: i64,
) -> case_fees::NewAgreement<'static> {
    case_fees::NewAgreement {
        case_id,
        client_contact_id: Some(client_id),
        fee_kind: "contratual_fixo",
        amount_cents: Some(300_000),
        success_bps: None,
        minimum_cents: None,
        hourly_config_id: None,
        contract_reference: Some("Aditivo 1"),
        contract_reference_date: Some("2027-02-01"),
        contract_filed_on: Some("2027-02-02"),
        retention_clause: None,
        effective_on: "2027-02-01",
        previous_fee: case_fees::PreviousFee {
            adds: Some(false),
            replaced: &[],
        },
        membership_id,
        actor_id,
    }
}

async fn assert_version_history(firm: &Firm, case_id: i64, first: i64, second: i64) -> laravel::Result<()> {
    let rows = case_fees::agreements(firm.id, case_id).await?;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (rows[0].id, rows[0].version, rows[0].supersedes_id),
        (second, 2, Some(first))
    );
    assert_eq!(rows[0].contract_reference.as_deref(), Some("Aditivo 1"));
    assert!(!rows[0].has_retention_clause);
    assert_eq!(rows[1].contract_reference.as_deref(), Some("Contrato 2027-01"));
    assert!(rows[1].has_retention_clause);
    assert_eq!(
        case_fees::retention_clause(firm.id, first).await?.as_deref(),
        Some("Retenção até R$ 1.000,00")
    );
    Ok(())
}

async fn assert_first_version_encrypted(firm: &Firm, first: i64) -> laravel::Result<()> {
    let encrypted =
        query!("SELECT contract_reference_encrypted FROM case_fee_agreements WHERE firm_id={firm.id} AND id={first}")
            .scalar::<Encrypted<String>>()
            .await?
            .expect("encrypted contract reference");
    assert_eq!(encrypted.as_str(), "Contrato 2027-01");
    assert!(
        query!("UPDATE case_fee_agreements SET amount_cents=1 WHERE firm_id={firm.id} AND id={first}")
            .update()
            .await
            .is_err()
    );
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.case_fee_agreement.created' AND subject_id={first}")
            .scalar::<serde_json::Value>().await?.expect("agreement audit"),
        json!({"kind":"contratual_fixo","version":1})
    );
    Ok(())
}

#[laravel::test]
async fn case_fee_pages_encrypt_browser_history(app: Application) -> laravel::Result<()> {
    let (_, admin, legal_case, _, _) = setup().await?;
    for path in [
        format!("/erp/juridico/cases/{}/honorarios", legal_case.id),
        "/erp/financeiro/honorarios-sucumbencia".to_owned(),
        "/erp/financeiro/honorarios-sucumbencia/rateios".to_owned(),
    ] {
        let response = app.get(&path).acting_as(&admin).await;
        response.assert_ok();
        assert!(
            response.assert_inertia().page().encrypt_history,
            "history encryption for {path}"
        );
    }
    Ok(())
}

#[laravel::test]
async fn conditional_events_create_no_forecast_title_and_receivables_are_unique_and_generic(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup().await?;
    let before = finance_collection::cash_flow(firm.id, "2027-03-01", "2027-03-31", "day", None).await?;
    assert!(before.iter().all(|row| row.projected_in_cents == "0"));
    let (conditional, title_id) = conditional_receivable(&firm, &admin, legal_case.id, client_id).await?;
    assert_realization_blocked_and_titled(&firm, &admin, conditional, title_id).await?;
    assert_stage_change_rejected_until_cancel(&firm, &admin, conditional).await?;
    advance(firm.id, &admin, conditional, "cancelado", None).await?;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelado")
    );
    let rows = case_fees::events(firm.id, legal_case.id).await?;
    assert_eq!(
        rows[0].case_reference,
        legal_case.case_number.as_deref().unwrap_or_default()
    );
    Ok(())
}

async fn conditional_receivable(
    firm: &Firm,
    admin: &User,
    case_id: i64,
    client_id: i64,
) -> laravel::Result<(i64, i64)> {
    let conditional = event(
        firm.id,
        admin,
        case_id,
        Some(client_id),
        None,
        None,
        "contratual",
        12_000,
    )
    .await?;
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.case_fee_event.created' AND subject_id={conditional}")
            .scalar::<serde_json::Value>().await?.expect("event audit"),
        json!({"kind":"contratual","stage":"previsao_condicional"})
    );
    assert_eq!(query!("SELECT count(*) FROM finance_titles WHERE firm_id={firm.id} AND id IN (SELECT receivable_title_id FROM case_fee_events WHERE firm_id={firm.id} AND id={conditional})").scalar::<i64>().await?, Some(0));
    advance(firm.id, admin, conditional, "a_receber", None).await?;
    let title_id =
        query!("SELECT receivable_title_id FROM case_fee_events WHERE firm_id={firm.id} AND id={conditional}")
            .scalar::<i64>()
            .await?
            .expect("receivable title");
    assert_eq!(
        query!("SELECT count(*) FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    let projected = finance_collection::cash_flow(firm.id, "2027-03-01", "2027-03-31", "day", None).await?;
    assert!(projected.iter().any(|row| row.projected_in_cents == "12000"));
    Ok((conditional, title_id))
}

async fn assert_realization_blocked_and_titled(
    firm: &Firm,
    admin: &User,
    conditional: i64,
    title_id: i64,
) -> laravel::Result<()> {
    assert!(
        case_fees::transition_event(
            firm.id,
            conditional,
            "receita_realizada",
            "2027-03-12",
            "Recebimento",
            None,
            member(firm.id, admin.id).await?,
            admin.id
        )
        .await
        .is_err()
    );
    let description = query!("SELECT description FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
        .scalar::<Encrypted<String>>()
        .await?
        .expect("title description");
    assert_eq!(
        description.as_str(),
        format!("Honorários advocatícios — Processo/Título nº {title_id} — Ref. 03/2027")
    );
    Ok(())
}

async fn assert_stage_change_rejected_until_cancel(firm: &Firm, admin: &User, conditional: i64) -> laravel::Result<()> {
    assert!(advance(firm.id, admin, conditional, "a_receber", None).await.is_err());
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.case_fee_event.transitioned' AND subject_id={conditional} ORDER BY id LIMIT 1")
            .scalar::<serde_json::Value>().await?.expect("transition audit"),
        json!({"kind":"contratual","from":"previsao_condicional","to":"a_receber"})
    );
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn encrypted_case_fee_fields_rotate_from_previous_key(_: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup().await?;
    let membership_id = member(firm.id, admin.id).await?;
    let id = case_fees::create_agreement(
        firm.id,
        rotation_input(legal_case.id, client_id, membership_id, admin.id),
    )
    .await?;
    let event_id = event(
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
    let membership_id = member(firm.id, admin.id).await?;
    cancel_with_reason(&firm, &admin, membership_id, event_id).await?;
    seed_previous_key_ciphertexts(firm.id, id, event_id).await?;
    assert_eq!(case_fees::rotate_encrypted_fields().await?, 3);
    assert_rotated_agreement(firm.id, id).await?;
    assert_rotated_cancel_reason(firm.id, event_id).await?;
    Ok(())
}

fn rotation_input(case_id: i64, client_id: i64, membership_id: i64, actor_id: i64) -> case_fees::NewAgreement<'static> {
    case_fees::NewAgreement {
        case_id,
        client_contact_id: Some(client_id),
        fee_kind: "contratual_fixo",
        amount_cents: Some(50_000),
        success_bps: None,
        minimum_cents: None,
        hourly_config_id: None,
        contract_reference: Some("Contrato teste"),
        contract_reference_date: Some("2027-01-01"),
        contract_filed_on: Some("2027-01-02"),
        retention_clause: Some("Retenção teste"),
        effective_on: "2027-01-01",
        previous_fee: case_fees::PreviousFee {
            adds: Some(false),
            replaced: &[],
        },
        membership_id,
        actor_id,
    }
}

async fn cancel_with_reason(firm: &Firm, admin: &User, membership_id: i64, event_id: i64) -> laravel::Result<()> {
    case_fees::transition_event(
        firm.id,
        event_id,
        "cancelado",
        "2027-02-01",
        "Cancelado",
        Some("Motivo antigo criptografado"),
        membership_id,
        admin.id,
    )
    .await?;
    Ok(())
}

async fn seed_previous_key_ciphertexts(firm_id: i64, id: i64, event_id: i64) -> laravel::Result<()> {
    let old_reference = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Contrato chave antiga")?;
    let old_retention = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Retenção chave antiga")?;
    let old_reason = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Motivo antigo criptografado")?;
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.case_fee_key_rotation','on',true)").statement().await?;
        tx.query("UPDATE case_fee_agreements SET contract_reference_encrypted=$1,retention_clause_encrypted=$2 WHERE firm_id=$3 AND id=$4")
            .bind(old_reference).bind(old_retention).bind(firm_id).bind(id).update().await?;
        tx.query("UPDATE case_fee_events SET cancel_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_reason).bind(firm_id).bind(event_id).update().await?;
        Ok(())
    }).await?;
    Ok(())
}

async fn assert_rotated_agreement(firm_id: i64, id: i64) -> laravel::Result<()> {
    let (reference,retention)=query!("SELECT contract_reference_encrypted,retention_clause_encrypted FROM case_fee_agreements WHERE firm_id={firm_id} AND id={id}")
        .select_one_as::<(Encrypted<String>,Encrypted<String>)>().await?.expect("rotated fields");
    assert!(!reference.uses_previous_key());
    assert!(!retention.uses_previous_key());
    assert_eq!(reference.as_str(), "Contrato chave antiga");
    assert_eq!(retention.as_str(), "Retenção chave antiga");
    Ok(())
}

async fn assert_rotated_cancel_reason(firm_id: i64, event_id: i64) -> laravel::Result<()> {
    let reason =
        query!("SELECT cancel_reason_encrypted FROM case_fee_events WHERE firm_id={firm_id} AND id={event_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .expect("rotated cancellation reason");
    assert!(!reason.uses_previous_key());
    assert_eq!(reason.as_str(), "Motivo antigo criptografado");
    Ok(())
}

#[laravel::test]
async fn concurrent_final_sucumbencia_settlements_create_one_lawyer_payable(_: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, _, opposing_id) = setup().await?;
    let account_id = account(firm.id, &admin).await?;
    let admin_member = member(firm.id, admin.id).await?;
    set_sociedade_caixa(firm.id).await?;
    set_vinculo(firm.id, admin_member, "empregado").await?;
    create_concurrent_split_agreement(&firm, &admin, admin_member).await?;
    let event_id = sucumbencia_event(&firm, &admin, legal_case.id, opposing_id, admin_member).await?;
    advance(firm.id, &admin, event_id, "a_receber", None).await?;
    let title_ids = query!(
        "SELECT ft.finance_title_id FROM case_fee_event_titles ft
            JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
            WHERE ft.firm_id={firm.id} AND ft.event_id={event_id} AND t.status='aberto' ORDER BY ft.finance_title_id"
    )
    .select_as::<(i64,)>()
    .await?;
    assert_eq!(title_ids.len(), 2);
    settle_concurrently(&firm, &admin, account_id, admin_member, &title_ids).await?;
    assert_eq!(
        query!("SELECT stage FROM case_fee_events WHERE firm_id={firm.id} AND id={event_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("receita_realizada")
    );
    assert_eq!(
        query!("SELECT count(*) FROM case_fee_distributions d JOIN finance_titles t ON t.firm_id=d.firm_id AND t.id=d.finance_title_id WHERE d.firm_id={firm.id} AND d.event_id={event_id} AND d.owner_kind='lawyer' AND t.kind='pagar' AND t.status='aberto'")
            .scalar::<i64>().await?,
        Some(1)
    );
    Ok(())
}

async fn create_concurrent_split_agreement(firm: &Firm, admin: &User, membership: i64) -> laravel::Result<()> {
    case_fees::create_split_agreement(
        firm.id,
        case_fees::NewSplitAgreement {
            member_id: membership,
            firm_bps: 7_000,
            lawyer_bps: 3_000,
            signed_reference: "Acordo concorrente 70/30",
            valid_from: "2027-01-01",
            valid_until: None,
            membership_id: membership,
            actor_id: admin.id,
        },
    )
    .await?;
    Ok(())
}

async fn settle_concurrently(
    firm: &Firm,
    admin: &User,
    account_id: i64,
    admin_member: i64,
    title_ids: &[(i64,)],
) -> laravel::Result<()> {
    let settle = |title_id| {
        finance::settle_title(
            firm.id,
            title_id,
            finance::NewSettlement {
                account_id,
                principal_cents: if title_id == title_ids[0].0 { 1_400_000 } else { 600_000 },
                acrescimo_cents: 0,
                desconto_cents: 0,
                paid_on: "2027-03-12",
                created_by: admin_member,
                audit_user_id: admin.id,
            },
        )
    };
    let concurrent = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(settle(title_ids[0].0), settle(title_ids[1].0))
    })
    .await
    .expect("concurrent final settlements must not deadlock");
    concurrent.0?;
    concurrent.1?;
    Ok(())
}
