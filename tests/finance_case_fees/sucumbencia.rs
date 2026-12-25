use super::*;

struct SplitFixture {
    firm: Firm,
    admin: User,
    account_id: i64,
    member: i64,
    case_id: i64,
    event_id: i64,
    first: (i64, i64),
    second: (i64, i64),
}

#[laravel::test]
async fn split_sucumbencia_receives_by_title_and_realizes_only_after_all_titles_settle(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, legal_case, _, opposing_id) = setup().await?;
    // The movements below have happened: a later one would be forecast.
    app.travel_to("2027-04-05T15:00:00Z".parse::<Timestamp>()?);
    let account_id = account(firm.id, &admin).await?;
    let admin_member = member(firm.id, admin.id).await?;
    set_sociedade_caixa(firm.id).await?;
    set_vinculo(firm.id, admin_member, "empregado").await?;
    create_70_30_agreement(firm.id, &admin, admin_member).await?;
    let event_id = sucumbencia_event(&firm, &admin, legal_case.id, opposing_id, admin_member).await?;
    advance(firm.id, &admin, event_id, "a_receber", None).await?;
    let title_rows = assert_split_title_rows(firm.id, event_id).await?;
    let fixture = SplitFixture {
        case_id: legal_case.id,
        first: (title_rows[0].0, title_rows[0].1),
        second: (title_rows[1].0, title_rows[1].1),
        firm,
        admin,
        account_id,
        member: admin_member,
        event_id,
    };
    realize_split_fee(&fixture).await?;
    reverse_and_resettle(&fixture).await?;
    replace_and_reverse_lawyer_payout(&fixture).await?;
    Ok(())
}

async fn settle_row(fixture: &SplitFixture, row: (i64, i64), paid_on: &str) -> laravel::Result<()> {
    settle_full(
        fixture.firm.id,
        &fixture.admin,
        fixture.account_id,
        fixture.member,
        row.0,
        row.1,
        paid_on,
    )
    .await?;
    Ok(())
}

async fn realize_split_fee(fixture: &SplitFixture) -> laravel::Result<()> {
    settle_row(fixture, fixture.first, "2027-03-12").await?;
    assert_partially_settled(&fixture.firm, fixture.case_id, fixture.event_id).await?;
    settle_row(fixture, fixture.second, "2027-03-12").await?;
    assert_realized_books(&fixture.firm, &fixture.admin, fixture.case_id, fixture.event_id).await
}

async fn reverse_and_resettle(fixture: &SplitFixture) -> laravel::Result<()> {
    let (firm, admin, member, event) = (&fixture.firm, &fixture.admin, fixture.member, fixture.event_id);
    let case_id = fixture.case_id;
    undo_firm_receipt(firm, admin, member, event, fixture.first.0).await?;
    assert_stage(firm, case_id, event, "a_receber", "fee event after reversal").await?;
    undo_lawyer_receipt(firm, admin, member, event, fixture.second.0).await?;
    settle_row(fixture, fixture.second, "2027-03-22").await?;
    assert_stage(firm, case_id, event, "a_receber", "still partial").await?;
    settle_row(fixture, fixture.first, "2027-03-22").await?;
    assert_stage(firm, case_id, event, "receita_realizada", "realized again").await
}

async fn replace_and_reverse_lawyer_payout(fixture: &SplitFixture) -> laravel::Result<()> {
    let (firm, admin, member, event) = (&fixture.firm, &fixture.admin, fixture.member, fixture.event_id);
    let replacement = assert_replacement_payable(firm.id, event).await?;
    settle_full(
        firm.id,
        admin,
        fixture.account_id,
        member,
        replacement.0,
        600_000,
        "2027-03-23",
    )
    .await?;
    let active_lawyer_receipt = assert_lawyer_receipt_is_locked(firm, admin, member, fixture.second.0).await?;
    let payout_settlement = query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={replacement.0} AND reversed_by_entry_id IS NULL")
        .scalar::<i64>().await?.expect("active lawyer payout");
    finance::undo_title_settlement(firm.id, payout_settlement, member, admin.id, "2027-03-25").await?;
    finance::undo_title_settlement(firm.id, active_lawyer_receipt, member, admin.id, "2027-03-26").await?;
    assert_stage(firm, fixture.case_id, event, "a_receber", "event after lawyer reversal").await?;
    assert_replacement_cancelled(firm.id, replacement.0).await
}

async fn assert_replacement_cancelled(firm_id: i64, replacement_id: i64) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT t.status FROM finance_titles t WHERE t.firm_id={firm_id} AND t.id={replacement_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelado")
    );
    Ok(())
}

async fn create_70_30_agreement(firm_id: i64, admin: &User, membership: i64) -> laravel::Result<()> {
    case_fees::create_split_agreement(
        firm_id,
        case_fees::NewSplitAgreement {
            member_id: membership,
            firm_bps: 7_000,
            lawyer_bps: 3_000,
            signed_reference: "Acordo 70/30",
            valid_from: "2027-01-01",
            valid_until: None,
            membership_id: membership,
            actor_id: admin.id,
        },
    )
    .await?;
    Ok(())
}

async fn assert_split_title_rows(
    firm_id: i64,
    event_id: i64,
) -> laravel::Result<Vec<(i64, i64, String, String, Encrypted<String>)>> {
    let title_rows = query!(
        "SELECT ft.finance_title_id,ft.amount_cents,c.code,t.kind,t.description FROM case_fee_event_titles ft
        JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
        JOIN finance_categories c ON c.firm_id=t.firm_id AND c.id=t.category_id
        WHERE ft.firm_id={firm_id} AND ft.event_id={event_id} ORDER BY c.code"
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
    Ok(title_rows)
}

async fn assert_partially_settled(firm: &Firm, case_id: i64, event_id: i64) -> laravel::Result<()> {
    let partial = fee_event(firm, case_id, event_id, "fee event").await?;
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
    Ok(())
}

async fn assert_realized_books(firm: &Firm, admin: &User, case_id: i64, event_id: i64) -> laravel::Result<()> {
    let realized = fee_event(firm, case_id, event_id, "fee event").await?;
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
    Ok(())
}

async fn undo_firm_receipt(
    firm: &Firm,
    admin: &User,
    membership: i64,
    event_id: i64,
    first_title_id: i64,
) -> laravel::Result<()> {
    let settlement_id = query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={first_title_id} AND reversed_by_entry_id IS NULL")
        .scalar::<i64>().await?.expect("firm title settlement");
    finance::undo_title_settlement(firm.id, settlement_id, membership, admin.id, "2027-03-20").await?;
    assert_eq!(query!("SELECT t.status FROM case_fee_distributions d JOIN finance_titles t ON t.firm_id=d.firm_id AND t.id=d.finance_title_id
        WHERE d.firm_id={firm.id} AND d.event_id={event_id} AND d.owner_kind='lawyer' ORDER BY d.id DESC LIMIT 1")
        .scalar::<String>().await?.as_deref(),Some("aberto"));
    Ok(())
}

async fn undo_lawyer_receipt(
    firm: &Firm,
    admin: &User,
    membership: i64,
    event_id: i64,
    second_title_id: i64,
) -> laravel::Result<()> {
    let lawyer_receipt_settlement = query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={second_title_id} AND reversed_by_entry_id IS NULL")
        .scalar::<i64>().await?.expect("lawyer receipt settlement");
    finance::undo_title_settlement(firm.id, lawyer_receipt_settlement, membership, admin.id, "2027-03-21").await?;
    assert_eq!(query!("SELECT t.status FROM case_fee_distributions d JOIN finance_titles t ON t.firm_id=d.firm_id AND t.id=d.finance_title_id
        WHERE d.firm_id={firm.id} AND d.event_id={event_id} AND d.owner_kind='lawyer' ORDER BY d.id DESC LIMIT 1")
        .scalar::<String>().await?.as_deref(),Some("cancelado"));
    Ok(())
}

async fn assert_replacement_payable(firm_id: i64, event_id: i64) -> laravel::Result<(i64, String)> {
    let replacement_payable = query!("SELECT t.id,t.status FROM case_fee_distributions d JOIN finance_titles t ON t.firm_id=d.firm_id AND t.id=d.finance_title_id
        WHERE d.firm_id={firm_id} AND d.event_id={event_id} AND d.owner_kind='lawyer' ORDER BY d.id DESC LIMIT 1")
        .select_one_as::<(i64,String)>().await?.expect("replacement lawyer payable");
    assert_ne!(replacement_payable.1, "cancelado");
    Ok(replacement_payable)
}

async fn assert_lawyer_receipt_is_locked(
    firm: &Firm,
    admin: &User,
    membership: i64,
    second_title_id: i64,
) -> laravel::Result<i64> {
    let active_lawyer_receipt = query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={second_title_id} AND reversed_by_entry_id IS NULL")
        .scalar::<i64>().await?.expect("active lawyer receipt");
    assert!(
        finance::undo_title_settlement(firm.id, active_lawyer_receipt, membership, admin.id, "2027-03-24")
            .await
            .is_err()
    );
    Ok(active_lawyer_receipt)
}

#[laravel::test]
async fn reciprocal_sucumbencia_keeps_two_gross_items_without_netting(_: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, _, opposing_id) = setup().await?;
    let membership_id = member(firm.id, admin.id).await?;
    let account_id = account(firm.id, &admin).await?;
    set_sociedade_caixa(firm.id).await?;
    set_vinculo(firm.id, membership_id, "socio").await?;
    let event_id = create_reciprocal_pair(&firm, &admin, legal_case.id, opposing_id, membership_id).await?;
    receive_on(firm.id, &admin, event_id, "2027-03-01").await?;
    let receivable = query!("SELECT ft.finance_title_id,ft.category_code FROM case_fee_event_titles ft WHERE ft.firm_id={firm.id} AND ft.event_id={event_id}")
        .select_one_as::<(i64,String)>().await?.expect("partner receipt");
    assert_eq!(receivable.1, "honorarios_sucumbencia");
    assert_gross_settlement_is_rejected(&firm, &admin, account_id, membership_id, receivable.0).await?;
    assert_default_responsible_is_used(&firm, &admin, legal_case.id, opposing_id, membership_id).await?;
    assert_reciprocal_over_limit_is_rejected(&firm, &admin, legal_case.id, opposing_id, membership_id).await?;
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.case_fee_reciprocal.created' AND subject_id={event_id}")
        .scalar::<serde_json::Value>().await?.expect("audit metadata"),json!({"kind":"sucumbencia_reciproca"}));
    Ok(())
}

async fn create_reciprocal_pair(
    firm: &Firm,
    admin: &User,
    case_id: i64,
    opposing_id: i64,
    membership_id: i64,
) -> laravel::Result<i64> {
    let event_id = case_fees::create_reciprocal(
        firm.id,
        case_fees::NewReciprocal {
            case_id,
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
    Ok(event_id)
}

async fn assert_gross_settlement_is_rejected(
    firm: &Firm,
    admin: &User,
    account_id: i64,
    membership_id: i64,
    receivable_id: i64,
) -> laravel::Result<()> {
    assert!(
        finance::settle_title(
            firm.id,
            receivable_id,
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
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={receivable_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aberto")
    );
    Ok(())
}

async fn assert_default_responsible_is_used(
    firm: &Firm,
    admin: &User,
    case_id: i64,
    opposing_id: i64,
    membership_id: i64,
) -> laravel::Result<()> {
    assert!(
        case_fees::create_reciprocal(
            firm.id,
            case_fees::NewReciprocal {
                case_id,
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
        query!("SELECT count(*) FROM finance_titles t JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id WHERE t.firm_id={firm.id} AND l.legal_case_id={case_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    Ok(())
}

async fn assert_reciprocal_over_limit_is_rejected(
    firm: &Firm,
    admin: &User,
    case_id: i64,
    opposing_id: i64,
    membership_id: i64,
) -> laravel::Result<()> {
    assert!(
        case_fees::create_reciprocal(
            firm.id,
            case_fees::NewReciprocal {
                case_id,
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
    Ok(())
}
