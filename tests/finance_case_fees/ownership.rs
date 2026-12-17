use super::*;

#[laravel::test]
async fn sucumbencia_ownership_uses_relationship_and_agreed_bps(_: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, _, opposing_id) = setup().await?;
    let account_id = account(firm.id, &admin).await?;
    let admin_member = member(firm.id, admin.id).await?;
    query!("UPDATE firms SET legal_form='sociedade',tax_regime='lucro_presumido',revenue_recognition='caixa' WHERE id={firm.id}")
        .update().await?;
    query!("UPDATE firm_user SET vinculo='autonomo' WHERE firm_id={firm.id} AND id={admin_member}")
        .update()
        .await?;
    let autonomous = event(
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
    advance(firm.id, &admin, autonomous, "a_receber", None).await?;
    let autonomous_title = query!(
        "SELECT ft.finance_title_id,c.code,t.kind,t.amount_cents FROM case_fee_event_titles ft
        JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
        JOIN finance_categories c ON c.firm_id=t.firm_id AND c.id=t.category_id
        WHERE ft.firm_id={firm.id} AND ft.event_id={autonomous} AND t.status<>'cancelado'"
    )
    .select_one_as::<(i64, String, String, i64)>()
    .await?
    .expect("autonomous receivable title");
    assert_eq!(
        (
            autonomous_title.1.as_str(),
            autonomous_title.2.as_str(),
            autonomous_title.3
        ),
        ("sucumbencia_devida_advogado", "receber", 2_000_000)
    );
    advance(firm.id, &admin, autonomous, "receita_realizada", Some(account_id)).await?;
    let autonomous_split = query!("SELECT owner_kind,amount_cents,category_code FROM case_fee_distributions WHERE firm_id={firm.id} AND event_id={autonomous}")
        .select_one_as::<(String,i64,String)>().await?.expect("autonomous distribution");
    assert_eq!(
        autonomous_split,
        ("lawyer".into(), 2_000_000, "sucumbencia_devida_advogado".into())
    );
    assert_eq!(
        event_ledger(firm.id, autonomous).await?,
        vec![("sucumbencia_devida_advogado".into(), "entrada".into(), 2_000_000)]
    );
    let autonomous_books = finance_books::books_report(firm.id, admin.id, "2027-03", "2027-03").await?;
    assert_eq!(reported_revenue_cents(&autonomous_books), 0);

    query!("UPDATE firms SET legal_form='sociedade',tax_regime='lucro_presumido',revenue_recognition='caixa' WHERE id={firm.id}")
        .update().await?;
    query!("UPDATE firm_user SET vinculo='socio' WHERE firm_id={firm.id} AND id={admin_member}")
        .update()
        .await?;
    let partner = event(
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
    advance(firm.id, &admin, partner, "a_receber", None).await?;
    advance(firm.id, &admin, partner, "receita_realizada", Some(account_id)).await?;
    let partner_split = query!("SELECT owner_kind,amount_cents,category_code FROM case_fee_distributions WHERE firm_id={firm.id} AND event_id={partner}")
        .select_one_as::<(String,i64,String)>().await?.expect("partner distribution");
    assert_eq!(
        partner_split,
        ("firm".into(), 2_000_000, "honorarios_sucumbencia".into())
    );
    assert_eq!(
        event_ledger(firm.id, partner).await?,
        vec![("honorarios_sucumbencia".into(), "entrada".into(), 2_000_000)]
    );
    let partner_books = finance_books::books_report(firm.id, admin.id, "2027-03", "2027-03").await?;
    assert_eq!(reported_revenue_cents(&partner_books), 2_000_000);

    query!("UPDATE firm_user SET vinculo='empregado' WHERE firm_id={firm.id} AND id={admin_member}")
        .update()
        .await?;
    let pending = event(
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
    advance(firm.id, &admin, pending, "a_receber", None).await?;
    advance(firm.id, &admin, pending, "receita_realizada", Some(account_id)).await?;
    let holding = query!("SELECT owner_kind,amount_cents,category_code FROM case_fee_distributions WHERE firm_id={firm.id} AND event_id={pending}")
        .select_one_as::<(String,i64,String)>().await?.expect("holding distribution");
    assert_eq!(
        holding,
        ("holding".into(), 2_000_000, "sucumbencia_pendente_rateio".into())
    );
    assert_eq!(
        event_ledger(firm.id, pending).await?,
        vec![("sucumbencia_pendente_rateio".into(), "entrada".into(), 2_000_000)]
    );
    let pending_books = finance_books::books_report(firm.id, admin.id, "2027-03", "2027-03").await?;
    assert_eq!(reported_revenue_cents(&pending_books), 2_000_000);
    assert_eq!(
        reported_revenue_cents(&pending_books),
        reported_revenue_cents(&partner_books)
    );

    query!("UPDATE firm_user SET vinculo='associado' WHERE firm_id={firm.id} AND id={admin_member}")
        .update()
        .await?;
    let associate_pending = event(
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
    advance(firm.id, &admin, associate_pending, "a_receber", None).await?;
    let pending_title_id = query!(
        "SELECT finance_title_id FROM case_fee_event_titles WHERE firm_id={firm.id} AND event_id={associate_pending}"
    )
    .scalar::<i64>()
    .await?
    .expect("holding title before agreement");

    case_fees::create_split_agreement(
        firm.id,
        case_fees::NewSplitAgreement {
            member_id: admin_member,
            firm_bps: 7_000,
            lawyer_bps: 3_000,
            signed_reference: "Acordo de rateio 1",
            valid_from: "2027-01-01",
            valid_until: None,
            membership_id: admin_member,
            actor_id: admin.id,
        },
    )
    .await?;
    let old_pending_status =
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={pending_title_id}")
            .scalar::<String>()
            .await?
            .expect("superseded holding title");
    assert_eq!(old_pending_status, "cancelado");
    let reissued = query!("SELECT c.code,t.kind,t.amount_cents FROM case_fee_event_titles ft
        JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
        JOIN finance_categories c ON c.firm_id=t.firm_id AND c.id=t.category_id
        WHERE ft.firm_id={firm.id} AND ft.event_id={associate_pending} AND t.status<>'cancelado'
          AND NOT EXISTS(SELECT 1 FROM case_fee_event_titles child WHERE child.firm_id=ft.firm_id AND child.supersedes_id=ft.id)
        ORDER BY ft.category_code")
        .select_as::<(String,String,i64)>().await?;
    assert_eq!(
        reissued,
        vec![
            ("honorarios_sucumbencia".into(), "receber".into(), 1_400_000),
            ("sucumbencia_devida_advogado".into(), "receber".into(), 600_000),
        ]
    );
    assert!(
        case_fees::reclassify_paid_pending_event(firm.id, pending)
            .await
            .is_err()
    );
    assert_eq!(query!("SELECT count(*) FROM case_fee_event_titles ft JOIN finance_categories c ON c.firm_id=ft.firm_id AND c.code=ft.category_code
        WHERE ft.firm_id={firm.id} AND ft.event_id={pending} AND ft.category_code='sucumbencia_pendente_rateio' AND ft.amount_cents=2000000")
        .scalar::<i64>().await?,Some(1));
    advance(
        firm.id,
        &admin,
        associate_pending,
        "receita_realizada",
        Some(account_id),
    )
    .await?;
    assert_eq!(
        event_ledger(firm.id, associate_pending).await?,
        vec![
            ("honorarios_sucumbencia".into(), "entrada".into(), 1_400_000),
            ("sucumbencia_devida_advogado".into(), "entrada".into(), 600_000),
        ]
    );
    let split = event(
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
    advance(firm.id, &admin, split, "a_receber", None).await?;
    let split_receivable_titles = query!("SELECT c.code,t.kind,t.amount_cents,coalesce(l.contact_id,0) FROM case_fee_event_titles ft
        JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
        JOIN finance_categories c ON c.firm_id=t.firm_id AND c.id=t.category_id
        LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
        WHERE ft.firm_id={firm.id} AND ft.event_id={split} AND t.status<>'cancelado'
          AND NOT EXISTS(SELECT 1 FROM case_fee_event_titles child WHERE child.firm_id=ft.firm_id AND child.supersedes_id=ft.id)
        ORDER BY c.code")
        .select_as::<(String,String,i64,i64)>().await?;
    assert_eq!(
        split_receivable_titles,
        vec![
            (
                "honorarios_sucumbencia".into(),
                "receber".into(),
                1_400_000,
                opposing_id
            ),
            (
                "sucumbencia_devida_advogado".into(),
                "receber".into(),
                600_000,
                opposing_id
            ),
        ]
    );
    advance(firm.id, &admin, split, "receita_realizada", Some(account_id)).await?;
    assert_eq!(
        event_ledger(firm.id, split).await?,
        vec![
            ("honorarios_sucumbencia".into(), "entrada".into(), 1_400_000),
            ("sucumbencia_devida_advogado".into(), "entrada".into(), 600_000),
        ]
    );
    let split_books = finance_books::books_report(firm.id, admin.id, "2027-03", "2027-03").await?;
    assert_eq!(reported_revenue_cents(&split_books), 4_800_000);
    let rows = query!("SELECT owner_kind,amount_cents,category_code FROM case_fee_distributions WHERE firm_id={firm.id} AND event_id={split} ORDER BY owner_kind")
        .select_as::<(String,i64,String)>().await?;
    assert_eq!(
        rows.iter()
            .map(|row| (row.0.as_str(), row.1, row.2.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("firm", 1_400_000, "honorarios_sucumbencia"),
            ("lawyer", 600_000, "sucumbencia_devida_advogado")
        ]
    );
    let payable_title=query!("SELECT t.id,t.kind,c.code,t.amount_cents,t.description FROM case_fee_distributions d JOIN finance_titles t ON t.firm_id=d.firm_id AND t.id=d.finance_title_id JOIN finance_categories c ON c.firm_id=t.firm_id AND c.id=t.category_id WHERE d.firm_id={firm.id} AND d.event_id={split} AND d.owner_kind='lawyer'")
        .select_one_as::<(i64,String,String,i64,Encrypted<String>)>().await?.expect("lawyer payable title");
    assert_eq!(
        (payable_title.1.as_str(), payable_title.2.as_str(), payable_title.3),
        ("pagar", "sucumbencia_devida_advogado", 600_000)
    );
    assert_eq!(
        payable_title.4.as_str(),
        format!(
            "Honorários advocatícios — Processo/Título nº {} — Ref. 03/2027",
            payable_title.0
        )
    );
    let payout_entry = finance::settle_title(
        firm.id,
        payable_title.0,
        finance::NewSettlement {
            account_id,
            principal_cents: 600_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-20",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(query!("SELECT count(*) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={payable_title.0} AND entry_id={payout_entry}")
        .scalar::<i64>().await?,Some(1));
    let metadata=query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND subject_type='CaseFeeEvent' AND subject_id={split} AND action='finance.sucumbencia.distributed'")
        .scalar::<serde_json::Value>().await?.expect("distribution audit");
    assert_eq!(metadata, json!({"kind":"sucumbencia"}));
    Ok(())
}
