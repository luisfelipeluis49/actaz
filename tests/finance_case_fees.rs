use app::models::{Contact, Firm, LegalCase, User};
use app::seeders;
use app::services::{case_fees, finance, finance_books, finance_collection, payments};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::{self, query};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const OLD_KEY: &str = "fin-prev-key-1234567890123456789";

async fn setup(app: &Application) -> laravel::Result<(Firm, User, LegalCase, i64, i64)> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let client = create!(Contact::factory() {
        firm_id: firm.id,
        contact_type: "client",
        status: "active",
        name: "Cliente honorários",
    })
    .await?;
    let opposing = create!(Contact::factory() {
        firm_id: firm.id,
        contact_type: "lead",
        status: "active",
        name: "Parte adversa",
    })
    .await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(client.id),
        responsible_user_id: Some(admin.id),
        title: "Caso de honorários",
        case_number: Some("0000000-00.2027.8.26.0001"),
    })
    .await?;
    Ok((firm, admin, legal_case, client.id, opposing.id))
}

async fn member(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
            .scalar::<i64>()
            .await?
            .expect("seeded membership"),
    )
}

async fn permission_id(key: &str) -> laravel::Result<i64> {
    Ok(query!("SELECT id FROM permissions WHERE key={key}")
        .scalar::<i64>()
        .await?
        .expect("permission"))
}

async fn grant_permission(firm_id: i64, user_id: i64, key: &str) -> laravel::Result<()> {
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .expect("membership profile");
    let permission_id = permission_id(key).await?;
    query!("INSERT INTO profile_permission(profile_id,permission_id) VALUES({profile_id},{permission_id}) ON CONFLICT DO NOTHING")
        .insert().await?;
    Ok(())
}

async fn revoke_permission(firm_id: i64, user_id: i64, key: &str) -> laravel::Result<()> {
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .expect("membership profile");
    let permission_id = permission_id(key).await?;
    query!("DELETE FROM profile_permission WHERE profile_id={profile_id} AND permission_id={permission_id}")
        .delete()
        .await?;
    Ok(())
}

async fn account(firm_id: i64, actor: &User) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name: "Conta honorários",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2027-01-01",
            audit_user_id: actor.id,
        },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn event(
    firm_id: i64,
    actor: &User,
    case_id: i64,
    client_id: Option<i64>,
    opposing_id: Option<i64>,
    responsible: Option<i64>,
    kind: &str,
    amount_cents: i64,
) -> laravel::Result<i64> {
    case_fees::create_event(
        firm_id,
        case_fees::NewFeeEvent {
            case_id,
            agreement_id: None,
            kind,
            amount_cents,
            recognition_on: "2027-02-01",
            client_contact_id: client_id,
            opposing_contact_id: opposing_id,
            responsible_membership_id: responsible,
            evidence_reference: Some("Acórdão 123"),
            membership_id: member(firm_id, actor.id).await?,
            actor_id: actor.id,
        },
    )
    .await
}

async fn advance(
    firm_id: i64,
    actor: &User,
    event_id: i64,
    stage: &str,
    account_id: Option<i64>,
) -> laravel::Result<Option<i64>> {
    if stage == "receita_realizada" {
        let account_id = account_id.ok_or_else(|| laravel::abort(422))?;
        let title_rows = query!("SELECT ft.finance_title_id,t.amount_cents FROM case_fee_event_titles ft
            JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
            WHERE ft.firm_id={firm_id} AND ft.event_id={event_id} AND t.status<>'cancelado'
              AND NOT EXISTS(SELECT 1 FROM case_fee_event_titles child WHERE child.firm_id=ft.firm_id AND child.supersedes_id=ft.id)
            ORDER BY ft.id")
            .select_as::<(i64,i64)>().await?;
        let membership_id = member(firm_id, actor.id).await?;
        for (title_id, amount_cents) in title_rows {
            finance::settle_title(
                firm_id,
                title_id,
                finance::NewSettlement {
                    account_id,
                    principal_cents: amount_cents,
                    acrescimo_cents: 0,
                    desconto_cents: 0,
                    paid_on: "2027-03-12",
                    created_by: membership_id,
                    audit_user_id: actor.id,
                },
            )
            .await?;
        }
        return Ok(None);
    }
    case_fees::transition_event(
        firm_id,
        event_id,
        stage,
        "2027-03-01",
        "Mandado / liquidação 123",
        (stage == "cancelado").then_some("Erro de lançamento"),
        member(firm_id, actor.id).await?,
        actor.id,
    )
    .await
}

async fn receive_on(firm_id: i64, actor: &User, event_id: i64, on: &str) -> laravel::Result<Option<i64>> {
    case_fees::transition_event(
        firm_id,
        event_id,
        "a_receber",
        on,
        "Liquidação final 321",
        None,
        member(firm_id, actor.id).await?,
        actor.id,
    )
    .await
}

async fn event_ledger(firm_id: i64, event_id: i64) -> laravel::Result<Vec<(String, String, i64)>> {
    query!("SELECT c.code,e.direction,sum(e.amount_cents)::bigint FROM case_fee_event_titles ft
        JOIN finance_title_settlements s ON s.firm_id=ft.firm_id AND s.title_id=ft.finance_title_id AND s.reversed_by_entry_id IS NULL
        JOIN finance_entries e ON e.firm_id=s.firm_id AND e.id=s.entry_id
        JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
        WHERE ft.firm_id={firm_id} AND ft.event_id={event_id} GROUP BY c.code,e.direction ORDER BY c.code,e.direction")
        .select_as::<(String,String,i64)>().await
}

#[laravel::test]
async fn concurrent_receivable_transition_creates_one_title_transition_and_audit(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, legal_case, _, opposing_id) = setup(&app).await?;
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
async fn provider_settlement_uses_lifecycle_and_blocks_generic_undo(app: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup(&app).await?;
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
    let (firm, admin, legal_case, client_id, _) = setup(&app).await?;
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
    let (firm, admin, legal_case, _, opposing_id) = setup(&app).await?;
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

fn reported_revenue_cents(report: &finance_books::BooksReport) -> i64 {
    report
        .cash_basis
        .iter()
        .filter(|row| row.direction == "entrada")
        .map(|row| row.total_cents.parse::<i64>().unwrap_or_default())
        .sum()
}

#[laravel::test]
async fn agreement_versions_are_append_only_and_retention_is_decryptable(app: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup(&app).await?;
    let membership_id = member(firm.id, admin.id).await?;
    let first = case_fees::create_agreement(
        firm.id,
        case_fees::NewAgreement {
            case_id: legal_case.id,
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
            membership_id,
            actor_id: admin.id,
        },
    )
    .await?;
    let second = case_fees::create_agreement(
        firm.id,
        case_fees::NewAgreement {
            case_id: legal_case.id,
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
            membership_id,
            actor_id: admin.id,
        },
    )
    .await?;
    let rows = case_fees::agreements(firm.id, legal_case.id).await?;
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
    let (_, admin, legal_case, _, _) = setup(&app).await?;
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
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup(&app).await?;
    let before = finance_collection::cash_flow(firm.id, "2027-03-01", "2027-03-31", "day", None).await?;
    assert!(before.iter().all(|row| row.projected_in_cents == "0"));
    let conditional = event(
        firm.id,
        &admin,
        legal_case.id,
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
    advance(firm.id, &admin, conditional, "a_receber", None).await?;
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
    assert!(advance(firm.id, &admin, conditional, "a_receber", None).await.is_err());
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.case_fee_event.transitioned' AND subject_id={conditional} ORDER BY id LIMIT 1")
            .scalar::<serde_json::Value>().await?.expect("transition audit"),
        json!({"kind":"contratual","from":"previsao_condicional","to":"a_receber"})
    );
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

#[laravel::test]
async fn sucumbencia_ownership_uses_relationship_and_agreed_bps(app: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, _, opposing_id) = setup(&app).await?;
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

#[laravel::test]
async fn split_sucumbencia_receives_by_title_and_realizes_only_after_all_titles_settle(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, legal_case, _, opposing_id) = setup(&app).await?;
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
async fn reciprocal_sucumbencia_keeps_two_gross_items_without_netting(app: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, _, opposing_id) = setup(&app).await?;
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

#[laravel::test]
async fn destaque_requires_written_filed_agreement_and_warns_after_issuance(app: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup(&app).await?;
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
    let (firm, admin, legal_case, client_id, _) = setup(&app).await?;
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

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

#[laravel::test(app = app_with_previous_key)]
async fn encrypted_case_fee_fields_rotate_from_previous_key(app: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup(&app).await?;
    let membership_id = member(firm.id, admin.id).await?;
    let id = case_fees::create_agreement(
        firm.id,
        case_fees::NewAgreement {
            case_id: legal_case.id,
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
            membership_id,
            actor_id: admin.id,
        },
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
    let old_reference = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Contrato chave antiga")?;
    let old_retention = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Retenção chave antiga")?;
    let old_reason = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Motivo antigo criptografado")?;
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.case_fee_key_rotation','on',true)").statement().await?;
        tx.query("UPDATE case_fee_agreements SET contract_reference_encrypted=$1,retention_clause_encrypted=$2 WHERE firm_id=$3 AND id=$4")
            .bind(old_reference).bind(old_retention).bind(firm.id).bind(id).update().await?;
        tx.query("UPDATE case_fee_events SET cancel_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_reason).bind(firm.id).bind(event_id).update().await?;
        Ok(())
    }).await?;
    assert_eq!(case_fees::rotate_encrypted_fields().await?, 3);
    let (reference,retention)=query!("SELECT contract_reference_encrypted,retention_clause_encrypted FROM case_fee_agreements WHERE firm_id={firm.id} AND id={id}")
        .select_one_as::<(Encrypted<String>,Encrypted<String>)>().await?.expect("rotated fields");
    assert!(!reference.uses_previous_key());
    assert!(!retention.uses_previous_key());
    assert_eq!(reference.as_str(), "Contrato chave antiga");
    assert_eq!(retention.as_str(), "Retenção chave antiga");
    let reason =
        query!("SELECT cancel_reason_encrypted FROM case_fee_events WHERE firm_id={firm.id} AND id={event_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .expect("rotated cancellation reason");
    assert!(!reason.uses_previous_key());
    assert_eq!(reason.as_str(), "Motivo antigo criptografado");
    Ok(())
}

#[laravel::test]
async fn concurrent_final_sucumbencia_settlements_create_one_lawyer_payable(app: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, _, opposing_id) = setup(&app).await?;
    let account_id = account(firm.id, &admin).await?;
    let admin_member = member(firm.id, admin.id).await?;
    query!("UPDATE firms SET legal_form='sociedade',tax_regime='lucro_presumido',revenue_recognition='caixa' WHERE id={firm.id}")
        .update().await?;
    query!("UPDATE firm_user SET vinculo='empregado' WHERE firm_id={firm.id} AND id={admin_member}")
        .update()
        .await?;
    case_fees::create_split_agreement(
        firm.id,
        case_fees::NewSplitAgreement {
            member_id: admin_member,
            firm_bps: 7_000,
            lawyer_bps: 3_000,
            signed_reference: "Acordo concorrente 70/30",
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
    let title_ids = query!(
        "SELECT ft.finance_title_id FROM case_fee_event_titles ft
            JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
            WHERE ft.firm_id={firm.id} AND ft.event_id={event_id} AND t.status='aberto' ORDER BY ft.finance_title_id"
    )
    .select_as::<(i64,)>()
    .await?;
    assert_eq!(title_ids.len(), 2);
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

#[laravel::test]
async fn finance_access_hides_sealed_and_cross_firm_records_and_requires_finance_permission(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup(&app).await?;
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
    let (firm, admin, legal_case, client_id, opposing_id) = setup(&app).await?;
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
