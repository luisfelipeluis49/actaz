use super::*;

#[laravel::test]
async fn split_sucumbencia_receives_by_title_and_realizes_only_after_all_titles_settle(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, legal_case, _, opposing_id) = setup().await?;
    let account_id = account(firm.id, &admin).await?;
    let admin_member = member(firm.id, admin.id).await?;
    query!("UPDATE firms SET legal_form='sociedade',tax_regime='lucro_presumido',revenue_recognition='caixa' WHERE id={firm.id}").update().await?;
    query!("UPDATE firm_user SET vinculo='empregado' WHERE firm_id={firm.id} AND id={admin_member}")
        .update()
        .await?;
    case_fees::create_split_agreement(
        firm.id,
        case_fees::NewSplitAgreement {
            member_id: admin_member,
            firm_bps: 7_000,
            lawyer_bps: 3_000,
            signed_reference: "Acordo 70/30",
            valid_from: "2027-01-01",
            valid_until: None,
            membership_id: admin_member,
            actor_id: admin.id,
        },
    )
    .await?;
    let event_id = event(
        firm.id,
        &admin,
        legal_case.id,
        None,
        Some(opposing_id),
        Some(admin_member),
        "sucumbencia",
        2_000_000,
    )
    .await?;
    advance(firm.id, &admin, event_id, "a_receber", None).await?;
    let title_rows = query!(
        "SELECT ft.finance_title_id,ft.amount_cents,c.code,t.kind,t.description FROM case_fee_event_titles ft
        JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
        JOIN finance_categories c ON c.firm_id=t.firm_id AND c.id=t.category_id
        WHERE ft.firm_id={firm.id} AND ft.event_id={event_id} ORDER BY c.code"
    )
    .select_as::<(i64, i64, String, String, Encrypted<String>)>()
    .await?;
    assert_eq!(
        title_rows
            .iter()
            .map(|row| (row.2.as_str(), row.3.as_str(), row.1))
            .collect::<Vec<_>>(),
        vec![
            ("honorarios_sucumbencia", "receber", 1_400_000),
            ("sucumbencia_devida_advogado", "receber", 600_000),
        ]
    );
    for row in &title_rows {
        assert_eq!(
            row.4.as_str(),
            format!("Honorários advocatícios — Processo/Título nº {} — Ref. 03/2027", row.0)
        );
    }
    let first = &title_rows[0];
    finance::settle_title(
        firm.id,
        first.0,
        finance::NewSettlement {
            account_id,
            principal_cents: first.1,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-12",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let partial = case_fees::events(firm.id, legal_case.id)
        .await?
        .into_iter()
        .find(|row| row.id == event_id)
        .expect("fee event");
    assert_eq!(partial.stage, "a_receber");
    assert_eq!(
        partial
            .titles
            .iter()
            .filter(|title| title.is_current && title.status == "quitado")
            .count(),
        1
    );
    assert_eq!(
        partial
            .titles
            .iter()
            .filter(|title| title.is_current && title.status == "aberto")
            .count(),
        1
    );
    assert_eq!(
        query!("SELECT count(*) FROM case_fee_distributions WHERE firm_id={firm.id} AND event_id={event_id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    let second = &title_rows[1];
    finance::settle_title(
        firm.id,
        second.0,
        finance::NewSettlement {
            account_id,
            principal_cents: second.1,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-12",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let realized = case_fees::events(firm.id, legal_case.id)
        .await?
        .into_iter()
        .find(|row| row.id == event_id)
        .expect("fee event");
    assert_eq!(realized.stage, "receita_realizada");
    assert_eq!(
        event_ledger(firm.id, event_id).await?,
        vec![
            ("honorarios_sucumbencia".into(), "entrada".into(), 1_400_000),
            ("sucumbencia_devida_advogado".into(), "entrada".into(), 600_000),
        ]
    );
    let books = finance_books::books_report(firm.id, admin.id, "2027-03", "2027-03").await?;
    assert_eq!(reported_revenue_cents(&books), 1_400_000);
    assert_eq!(
        books
            .cash_book
            .iter()
            .filter(|row| row.direction == "entrada" && row.category_code == "honorarios_sucumbencia")
            .map(|row| row.total_cents.parse::<i64>().unwrap_or_default())
            .sum::<i64>(),
        1_400_000
    );
    assert_eq!(
        books
            .cash_book
            .iter()
            .filter(|row| row.category_code == "sucumbencia_devida_advogado")
            .map(|row| row.total_cents.parse::<i64>().unwrap_or_default())
            .sum::<i64>(),
        0
    );
    let settlement_id = query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={first.0} AND reversed_by_entry_id IS NULL")
        .scalar::<i64>().await?.expect("firm title settlement");
    finance::undo_title_settlement(firm.id, settlement_id, admin_member, admin.id, "2027-03-20").await?;
    let reopened = case_fees::events(firm.id, legal_case.id)
        .await?
        .into_iter()
        .find(|row| row.id == event_id)
        .expect("fee event after reversal");
    assert_eq!(reopened.stage, "a_receber");
    assert_eq!(query!("SELECT t.status FROM case_fee_distributions d JOIN finance_titles t ON t.firm_id=d.firm_id AND t.id=d.finance_title_id
        WHERE d.firm_id={firm.id} AND d.event_id={event_id} AND d.owner_kind='lawyer' ORDER BY d.id DESC LIMIT 1")
        .scalar::<String>().await?.as_deref(),Some("aberto"));

    let lawyer_receipt_settlement = query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={second.0} AND reversed_by_entry_id IS NULL")
        .scalar::<i64>().await?.expect("lawyer receipt settlement");
    finance::undo_title_settlement(firm.id, lawyer_receipt_settlement, admin_member, admin.id, "2027-03-21").await?;
    assert_eq!(query!("SELECT t.status FROM case_fee_distributions d JOIN finance_titles t ON t.firm_id=d.firm_id AND t.id=d.finance_title_id
        WHERE d.firm_id={firm.id} AND d.event_id={event_id} AND d.owner_kind='lawyer' ORDER BY d.id DESC LIMIT 1")
        .scalar::<String>().await?.as_deref(),Some("cancelado"));

    finance::settle_title(
        firm.id,
        second.0,
        finance::NewSettlement {
            account_id,
            principal_cents: second.1,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-22",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        case_fees::events(firm.id, legal_case.id)
            .await?
            .into_iter()
            .find(|row| row.id == event_id)
            .expect("still partial")
            .stage,
        "a_receber"
    );
    finance::settle_title(
        firm.id,
        first.0,
        finance::NewSettlement {
            account_id,
            principal_cents: first.1,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-22",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        case_fees::events(firm.id, legal_case.id)
            .await?
            .into_iter()
            .find(|row| row.id == event_id)
            .expect("realized again")
            .stage,
        "receita_realizada"
    );
    let replacement_payable = query!("SELECT t.id,t.status FROM case_fee_distributions d JOIN finance_titles t ON t.firm_id=d.firm_id AND t.id=d.finance_title_id
        WHERE d.firm_id={firm.id} AND d.event_id={event_id} AND d.owner_kind='lawyer' ORDER BY d.id DESC LIMIT 1")
        .select_one_as::<(i64,String)>().await?.expect("replacement lawyer payable");
    assert_ne!(replacement_payable.1, "cancelado");
    finance::settle_title(
        firm.id,
        replacement_payable.0,
        finance::NewSettlement {
            account_id,
            principal_cents: 600_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-23",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let active_lawyer_receipt = query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={second.0} AND reversed_by_entry_id IS NULL")
        .scalar::<i64>().await?.expect("active lawyer receipt");
    assert!(
        finance::undo_title_settlement(firm.id, active_lawyer_receipt, admin_member, admin.id, "2027-03-24")
            .await
            .is_err()
    );
    let payout_settlement = query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={replacement_payable.0} AND reversed_by_entry_id IS NULL")
        .scalar::<i64>().await?.expect("active lawyer payout");
    finance::undo_title_settlement(firm.id, payout_settlement, admin_member, admin.id, "2027-03-25").await?;
    finance::undo_title_settlement(firm.id, active_lawyer_receipt, admin_member, admin.id, "2027-03-26").await?;
    assert_eq!(
        case_fees::events(firm.id, legal_case.id)
            .await?
            .into_iter()
            .find(|row| row.id == event_id)
            .expect("event after lawyer reversal")
            .stage,
        "a_receber"
    );
    assert_eq!(
        query!("SELECT t.status FROM finance_titles t WHERE t.firm_id={firm.id} AND t.id={replacement_payable.0}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelado")
    );
    Ok(())
}

#[laravel::test]
async fn reciprocal_sucumbencia_keeps_two_gross_items_without_netting(_: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, _, opposing_id) = setup().await?;
    let membership_id = member(firm.id, admin.id).await?;
    let account_id = account(firm.id, &admin).await?;
    query!("UPDATE firms SET legal_form='sociedade',tax_regime='lucro_presumido',revenue_recognition='caixa' WHERE id={firm.id}").update().await?;
    query!("UPDATE firm_user SET vinculo='socio' WHERE firm_id={firm.id} AND id={membership_id}")
        .update()
        .await?;
    let event_id = case_fees::create_reciprocal(
        firm.id,
        case_fees::NewReciprocal {
            case_id: legal_case.id,
            opposing_contact_id: opposing_id,
            amount_to_firm_cents: 1_200_000,
            amount_from_client_cents: 800_000,
            recorded_on: "2027-02-01",
            evidence_reference: Some("Sentença"),
            responsible_membership_id: Some(membership_id),
            membership_id,
            actor_id: admin.id,
        },
    )
    .await?;
    let row = query!("SELECT e.amount_cents,r.amount_cents FROM case_fee_events e JOIN case_fee_reciprocal_obligations r ON r.firm_id=e.firm_id AND r.event_id=e.id WHERE e.firm_id={firm.id} AND e.id={event_id}")
        .select_one_as::<(i64,i64)>().await?.expect("reciprocal pair");
    assert_eq!(row, (1_200_000, 800_000));
    receive_on(firm.id, &admin, event_id, "2027-03-01").await?;
    let receivable = query!("SELECT ft.finance_title_id,ft.category_code FROM case_fee_event_titles ft WHERE ft.firm_id={firm.id} AND ft.event_id={event_id}")
        .select_one_as::<(i64,String)>().await?.expect("partner receipt");
    assert_eq!(receivable.1, "honorarios_sucumbencia");
    assert!(
        finance::settle_title(
            firm.id,
            receivable.0,
            finance::NewSettlement {
                account_id,
                principal_cents: 1_200_000,
                acrescimo_cents: 0,
                desconto_cents: 800_000,
                paid_on: "2027-03-02",
                created_by: membership_id,
                audit_user_id: admin.id,
            }
        )
        .await
        .is_err()
    );
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={receivable.0}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aberto")
    );
    assert!(
        case_fees::create_reciprocal(
            firm.id,
            case_fees::NewReciprocal {
                case_id: legal_case.id,
                opposing_contact_id: opposing_id,
                amount_to_firm_cents: 1,
                amount_from_client_cents: 1,
                recorded_on: "2027-02-01",
                evidence_reference: None,
                responsible_membership_id: None,
                membership_id,
                actor_id: admin.id,
            }
        )
        .await
        .is_ok(),
        "the case's responsible lawyer is used as the default"
    );
    assert_eq!(
        query!("SELECT count(*) FROM finance_titles t JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id WHERE t.firm_id={firm.id} AND l.legal_case_id={legal_case.id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert!(
        case_fees::create_reciprocal(
            firm.id,
            case_fees::NewReciprocal {
                case_id: legal_case.id,
                opposing_contact_id: opposing_id,
                amount_to_firm_cents: 400_000,
                amount_from_client_cents: 0,
                recorded_on: "2027-02-01",
                evidence_reference: None,
                responsible_membership_id: Some(membership_id),
                membership_id,
                actor_id: admin.id,
            }
        )
        .await
        .is_err()
    );
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.case_fee_reciprocal.created' AND subject_id={event_id}")
        .scalar::<serde_json::Value>().await?.expect("audit metadata"),json!({"kind":"sucumbencia_reciproca"}));
    Ok(())
}
