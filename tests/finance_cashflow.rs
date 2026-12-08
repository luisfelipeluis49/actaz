use std::str::FromStr;

use app::http::handlers::erp::finance::csv_text_cell;
use app::jobs::SweepCollectionReminders;
use app::models::{Contact, Firm, LegalCase, ProfilePermission, Task, User};
use app::seeders;
use app::services::{finance, finance_collection};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde_json::json;

const TITLES: &str = "/erp/financeiro/titulos";

fn date(value: &str) -> Date {
    Date::from_str(value).expect("valid test date")
}

#[test]
fn charges_round_components_and_handle_multa_bands() {
    use finance_collection::{EncargosMode, IndexRate, MultaBand};

    assert_eq!(finance_collection::multa_band(1_000), MultaBand::Allowed);
    assert_eq!(finance_collection::multa_band(1_001), MultaBand::Warning);
    assert_eq!(finance_collection::multa_band(2_000), MultaBand::Warning);
    assert_eq!(finance_collection::multa_band(2_001), MultaBand::Warning);
    assert_eq!(finance_collection::multa_band(10_000), MultaBand::Warning);
    assert_eq!(finance_collection::multa_band(10_001), MultaBand::Blocked);

    let indices = vec![
        IndexRate {
            series: "ipca".into(),
            month: date("2027-01-01"),
            rate_ppm: 12_000,
        },
        IndexRate {
            series: "ipca".into(),
            month: date("2027-02-01"),
            rate_ppm: 0,
        },
        IndexRate {
            series: "taxa_legal".into(),
            month: date("2027-01-01"),
            rate_ppm: 9_000,
        },
        IndexRate {
            series: "taxa_legal".into(),
            month: date("2027-02-01"),
            rate_ppm: 9_000,
        },
    ];
    let example = finance_collection::compute_charges(
        1_000_000,
        date("2027-01-01"),
        date("2027-03-01"),
        0,
        EncargosMode::Legal,
        None,
        &indices,
    )
    .unwrap();
    assert_eq!(example.correction_cents, 12_000);
    assert_eq!(example.interest_cents, 18_216);
    assert_eq!(example.total_cents, 1_030_216); // R$ 10.302,16

    let partial_month = finance_collection::compute_charges(
        100_000,
        date("2027-01-01"),
        date("2027-01-16"),
        0,
        EncargosMode::Legal,
        None,
        &[
            IndexRate {
                series: "ipca".into(),
                month: date("2027-01-01"),
                rate_ppm: 31_000,
            },
            IndexRate {
                series: "taxa_legal".into(),
                month: date("2027-01-01"),
                rate_ppm: 31_000,
            },
        ],
    )
    .unwrap();
    assert_eq!(partial_month.correction_cents, 1_500);
    assert_eq!(partial_month.interest_cents, 1_523);

    let subcent_interest = finance_collection::compute_charges(
        100,
        date("2027-01-01"),
        date("2027-02-01"),
        0,
        EncargosMode::Legal,
        None,
        &[
            IndexRate {
                series: "ipca".into(),
                month: date("2027-01-01"),
                rate_ppm: 4_900,
            },
            IndexRate {
                series: "taxa_legal".into(),
                month: date("2027-01-01"),
                rate_ppm: 44_900,
            },
        ],
    )
    .unwrap();
    assert_eq!(subcent_interest.interest_cents, 5);

    let due_on_month_end = finance_collection::compute_charges(
        15_500,
        date("2027-01-31"),
        date("2027-02-01"),
        0,
        EncargosMode::Legal,
        None,
        &[
            IndexRate {
                series: "ipca".into(),
                month: date("2027-01-01"),
                rate_ppm: 1_000,
            },
            IndexRate {
                series: "ipca".into(),
                month: date("2027-02-01"),
                rate_ppm: 50_000,
            },
            IndexRate {
                series: "taxa_legal".into(),
                month: date("2027-01-01"),
                rate_ppm: 0,
            },
        ],
    )
    .unwrap();
    assert_eq!(due_on_month_end.correction_cents, 1);

    let leap_february = finance_collection::compute_charges(
        10_000,
        date("2028-02-01"),
        date("2028-02-02"),
        0,
        EncargosMode::Legal,
        None,
        &[
            IndexRate {
                series: "ipca".into(),
                month: date("2028-02-01"),
                rate_ppm: 31_000,
            },
            IndexRate {
                series: "taxa_legal".into(),
                month: date("2028-02-01"),
                rate_ppm: 0,
            },
        ],
    )
    .unwrap();
    assert_eq!(leap_february.correction_cents, 11);

    let half_cent_correction = finance_collection::compute_charges(
        500,
        date("2027-01-01"),
        date("2027-02-01"),
        0,
        EncargosMode::Legal,
        None,
        &[
            IndexRate {
                series: "ipca".into(),
                month: date("2027-01-01"),
                rate_ppm: 1_000,
            },
            IndexRate {
                series: "taxa_legal".into(),
                month: date("2027-01-01"),
                rate_ppm: 0,
            },
        ],
    )
    .unwrap();
    assert_eq!(half_cent_correction.correction_cents, 1);
    let half_cent_multa = finance_collection::compute_charges(
        50,
        date("2027-01-01"),
        date("2027-02-01"),
        100,
        EncargosMode::None,
        None,
        &[],
    )
    .unwrap();
    assert_eq!(half_cent_multa.multa_cents, 1);

    let contractual = finance_collection::compute_charges(
        100_000,
        date("2027-01-01"),
        date("2027-02-01"),
        200,
        EncargosMode::Contractual,
        Some(100),
        &[],
    )
    .unwrap();
    assert_eq!(contractual.interest_cents, 1_000);
    assert_eq!(contractual.multa_cents, 2_000);
    assert_eq!(contractual.total_cents, 103_000);

    let negative_legal_rate = finance_collection::compute_charges(
        100_000,
        date("2027-01-01"),
        date("2027-02-01"),
        0,
        EncargosMode::Legal,
        None,
        &[
            IndexRate {
                series: "ipca".into(),
                month: date("2027-01-01"),
                rate_ppm: 0,
            },
            IndexRate {
                series: "taxa_legal".into(),
                month: date("2027-01-01"),
                rate_ppm: -50_000,
            },
        ],
    )
    .unwrap();
    assert_eq!(negative_legal_rate.interest_cents, 0);

    let missing = finance_collection::compute_charges(
        100_000,
        date("2027-01-01"),
        date("2027-02-01"),
        0,
        EncargosMode::Legal,
        None,
        &[IndexRate {
            series: "ipca".into(),
            month: date("2027-01-01"),
            rate_ppm: 0,
        }],
    )
    .unwrap_err();
    assert!(missing.contains("índice de 01/2027 não cadastrado"));
}

#[test]
fn reminder_slots_content_and_csv_are_safe() {
    use finance_collection::next_send_slot;

    assert_eq!(next_send_slot(date("2027-03-06"), 9, 0), (date("2027-03-08"), 9, 0));
    assert_eq!(next_send_slot(date("2027-01-01"), 9, 0), (date("2027-01-04"), 9, 0));
    assert_eq!(next_send_slot(date("2027-03-08"), 6, 15), (date("2027-03-08"), 9, 0));
    assert_eq!(next_send_slot(date("2027-03-08"), 19, 0), (date("2027-03-09"), 9, 0));

    let cnj = "4000001-11.2027.8.26.0100";
    let (subject, body) = finance_collection::reminder_content(42, date("2027-03-01"), 12_300);
    assert!(subject.contains("Título nº 42"));
    assert!(subject.contains("Ref. 03/2027"));
    assert!(!subject.contains(cnj));
    assert!(body.contains("R$ 123,00"));
    assert!(!body.contains(cnj));
    assert_eq!(csv_text_cell("=SUM(A1)"), "\"'=SUM(A1)\"");
    assert_eq!(csv_text_cell("nome, \"x\""), "\"nome, \"\"x\"\"\"");
}

async fn setup(app: &Application) -> laravel::Result<(Firm, User, User, User)> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin").await?;
    let supervised = user("supervisionado").await?;
    let collaborator = user("colaborador").await?;
    Ok((firm, admin, supervised, collaborator))
}

async fn user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn member_id(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn grant_permission(firm_id: i64, user_id: i64, key: &str) -> laravel::Result<()> {
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let permission_id = query!("SELECT id FROM permissions WHERE key={key}")
        .scalar::<i64>()
        .await?
        .unwrap();
    if !query!("SELECT EXISTS(SELECT 1 FROM profile_permission WHERE profile_id={profile_id} AND permission_id={permission_id})")
        .scalar::<bool>()
        .await?
        .unwrap_or(false)
    {
        create!(ProfilePermission { profile_id, permission_id }).await?;
    }
    Ok(())
}

async fn account(firm_id: i64, actor: &User, name: &str) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name,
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

async fn category(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code={code}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn contact(firm_id: i64, name: &str, email: bool, phone: bool) -> laravel::Result<i64> {
    let contact = create!(Contact::factory() {
        firm_id,
        contact_type: "client",
        name,
        email: email.then(|| format!("{}@example.com", name.replace(' ', "."))),
        phone: phone.then(|| "+5511999999999".to_owned()),
    })
    .await?;
    Ok(contact.id)
}

#[allow(clippy::too_many_arguments)]
async fn title(
    firm_id: i64,
    actor: &User,
    kind: &str,
    category_id: i64,
    amount_cents: i64,
    due_on: &str,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
    description: &str,
    document_number: Option<&str>,
    default_account_id: Option<i64>,
) -> laravel::Result<i64> {
    let ids = finance::create_titles(
        firm_id,
        finance::NewTitle {
            kind,
            category_id,
            default_account_id,
            contact_id,
            legal_case_id,
            description,
            document_number,
            issued_on: "2027-01-01",
            due_on,
            competence_month: "2027-01-01",
            amount_cents,
            installments: 1,
            created_by: member_id(firm_id, actor.id).await?,
            audit_user_id: actor.id,
        },
    )
    .await?;
    Ok(ids[0])
}

async fn entry(
    firm_id: i64,
    actor: &User,
    account_id: i64,
    category_id: i64,
    amount_cents: i64,
    direction: &str,
    occurred_on: &str,
) -> laravel::Result<i64> {
    finance::create_entry(
        firm_id,
        finance::NewEntry {
            account_id,
            category_id,
            amount_cents,
            direction,
            occurred_on,
            competence_month: "2027-03-01",
            description: "Lançamento de fluxo",
            contact_id: None,
            legal_case_id: None,
            created_by: member_id(firm_id, actor.id).await?,
            audit_user_id: actor.id,
        },
    )
    .await
}

#[laravel::test]
async fn cash_flow_separates_realized_projected_overdue_and_excluded_entries(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup(&app).await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}")
        .update()
        .await?;
    let account_a = account(firm.id, &admin, "Conta principal").await?;
    let account_b = account(firm.id, &admin, "Conta secundária").await?;
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let expenses = category(firm.id, "aluguel").await?;
    let personal = category(firm.id, "despesa_pessoal").await?;
    let third_party = category(firm.id, "valores_terceiros").await?;

    entry(firm.id, &admin, account_a, fees, 10_000, "entrada", "2027-03-02").await?;
    entry(firm.id, &admin, account_a, expenses, 1_000, "saida", "2027-03-03").await?;
    let personal_entry = entry(firm.id, &admin, account_a, personal, 10_000, "saida", "2027-03-04").await?;
    finance::reverse_entry(
        firm.id,
        personal_entry,
        "Estorno de despesa pessoal",
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-03-04",
    )
    .await?;
    let created_by = member_id(firm.id, admin.id).await?;
    let passivo_description = laravel::crypt::encrypt_string("Passivo")?;
    query!("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by)
        VALUES({firm.id},{account_a},{third_party},500,'entrada','2027-03-05','2027-03-01',{passivo_description},{created_by})")
        .insert().await?;
    finance::transfer(
        firm.id,
        finance::NewTransfer {
            from_account: account_a,
            to_account: account_b,
            amount_cents: 200,
            occurred_on: "2027-03-06",
            competence_month: "2027-03-01",
            description: "Transferência interna",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;

    let overdue = title(
        firm.id,
        &admin,
        "receber",
        fees,
        3_000,
        "2027-03-01",
        None,
        None,
        "Vencido",
        None,
        Some(account_a),
    )
    .await?;
    let projected = title(
        firm.id,
        &admin,
        "receber",
        fees,
        5_000,
        "2027-03-15",
        None,
        None,
        "A receber",
        None,
        Some(account_a),
    )
    .await?;
    let payable = title(
        firm.id,
        &admin,
        "pagar",
        expenses,
        1_000,
        "2027-03-20",
        None,
        None,
        "A pagar",
        None,
        Some(account_a),
    )
    .await?;
    finance::settle_title(
        firm.id,
        projected,
        finance::NewSettlement {
            account_id: account_a,
            principal_cents: 1_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-02-20",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;

    let rows = finance_collection::cash_flow(firm.id, "2027-03-01", "2027-03-31", "day", None).await?;
    let realized = rows
        .iter()
        .find(|row| row.period == "2027-03-02" && row.bucket == "Realizado")
        .unwrap();
    assert_eq!(realized.realized_in_cents, "10000");
    let personal_row = rows
        .iter()
        .find(|row| row.period == "2027-03-04" && row.bucket == "Pessoal")
        .unwrap();
    assert_eq!(personal_row.personal_expense_cents, "0");
    let overdue_row = rows.iter().find(|row| row.bucket == "Vencidos").unwrap();
    assert_eq!(overdue_row.projected_in_cents, "3000");
    assert!(
        !rows
            .iter()
            .any(|row| row.period == "2027-03-05" || row.period == "2027-03-06")
    );
    let future_in = rows
        .iter()
        .find(|row| row.period == "2027-03-15" && row.bucket == "Projetado")
        .unwrap();
    assert_eq!(future_in.projected_in_cents, "4000");
    let future_out = rows
        .iter()
        .find(|row| row.period == "2027-03-20" && row.bucket == "Projetado")
        .unwrap();
    assert_eq!(future_out.projected_out_cents, "1000");
    assert_eq!(rows.last().unwrap().running_balance_cents, "16000");
    assert_eq!(
        finance_collection::cash_flow(firm.id, "2027-03-01", "2027-03-31", "week", None).await?[0].period,
        "Vencidos"
    );
    assert!(
        finance_collection::cash_flow(firm.id, "2027-03-01", "2027-03-31", "week", None)
            .await?
            .iter()
            .any(|row| row.period == "2027-03-01")
    );
    assert!(
        finance_collection::cash_flow(firm.id, "2027-03-01", "2027-03-31", "month", None)
            .await?
            .iter()
            .any(|row| row.period == "2027-03")
    );
    let account_rows =
        finance_collection::cash_flow(firm.id, "2027-03-01", "2027-03-31", "day", Some(account_a)).await?;
    assert!(
        account_rows
            .iter()
            .any(|row| row.period == "2027-03-15" && row.projected_in_cents == "4000")
    );
    assert!(!account_rows.iter().any(|row| row.period == "2027-03-06"));
    assert_eq!(overdue, overdue);
    assert_eq!(payable, payable);
    Ok(())
}

#[laravel::test]
async fn aging_uses_sao_paulo_date_buckets_and_masks_sealed_cases(app: Application) -> laravel::Result<()> {
    let (firm, admin, supervised, _) = setup(&app).await?;
    grant_permission(firm.id, supervised.id, "finance.view").await?;
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let contact_id = contact(firm.id, "Cliente aging", true, false).await?;
    let due_today = title(
        firm.id,
        &admin,
        "receber",
        fees,
        100,
        "2027-03-09",
        Some(contact_id),
        None,
        "Fatura dia anterior",
        None,
        None,
    )
    .await?;
    let due_31 = title(
        firm.id,
        &admin,
        "receber",
        fees,
        200,
        "2027-02-07",
        Some(contact_id),
        None,
        "Fatura 31",
        None,
        None,
    )
    .await?;
    let due_61 = title(
        firm.id,
        &admin,
        "receber",
        fees,
        300,
        "2027-01-08",
        Some(contact_id),
        None,
        "Fatura 61",
        None,
        None,
    )
    .await?;
    let due_91 = title(
        firm.id,
        &admin,
        "receber",
        fees,
        400,
        "2026-12-09",
        Some(contact_id),
        None,
        "Fatura 91",
        None,
        None,
    )
    .await?;
    app.travel_to("2027-03-10T02:59:59Z".parse::<Timestamp>()?);
    let before_midnight = app.get("/erp/financeiro/inadimplencia").acting_as(&admin).await;
    before_midnight
        .assert_ok()
        .assert_inertia()
        .equals("today", "2027-03-09");

    app.travel_to("2027-03-10T03:00:00Z".parse::<Timestamp>()?);
    let page = app.get("/erp/financeiro/inadimplencia").acting_as(&admin).await;
    let inertia = page.assert_ok().assert_inertia();
    inertia.equals("today", "2027-03-10");
    let partial_contactless = title(
        firm.id,
        &admin,
        "receber",
        fees,
        600,
        "2027-03-01",
        None,
        None,
        "Parcial sem cliente vinculado",
        None,
        None,
    )
    .await?;
    let account_id = account(firm.id, &admin, "Conta aging parcial").await?;
    finance::settle_title(
        firm.id,
        partial_contactless,
        finance::NewSettlement {
            account_id,
            principal_cents: 200,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-02",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let rows = finance_collection::aging(firm.id, date("2027-03-10")).await?;
    assert_eq!(
        rows.iter().find(|row| row.title_id == Some(due_today)).unwrap().bucket,
        "1–30"
    );
    assert_eq!(
        rows.iter().find(|row| row.title_id == Some(due_31)).unwrap().bucket,
        "31–60"
    );
    assert_eq!(
        rows.iter().find(|row| row.title_id == Some(due_61)).unwrap().bucket,
        "61–90"
    );
    assert_eq!(
        rows.iter().find(|row| row.title_id == Some(due_91)).unwrap().bucket,
        ">90"
    );
    let contactless = rows
        .iter()
        .find(|row| row.title_id == Some(partial_contactless))
        .unwrap();
    assert_eq!(contactless.client_name.as_deref(), Some("Sem cliente vinculado"));
    assert_eq!(contactless.outstanding_cents, "400");
    let with_unlinked = app.get("/erp/financeiro/inadimplencia").acting_as(&admin).await;
    assert_eq!(
        with_unlinked.assert_ok().assert_inertia().page().props["totals"]["1–30"],
        "500"
    );

    let case_number = "4000001-11.2027.8.26.0100";
    let mut hidden = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Demanda sigilosa",
        case_number: Some(case_number.to_owned()),
        subject: Some("Assunto sigiloso".to_owned()),
        opposing_party: Some("Parte contrária sigilosa".to_owned()),
    })
    .await?;
    hidden.seal(admin.id).await?;
    let hidden_contact = contact(firm.id, "Cliente Confidencial", true, false).await?;
    let hidden_id = title(
        firm.id,
        &admin,
        "receber",
        fees,
        500,
        "2027-03-01",
        Some(hidden_contact),
        Some(hidden.id),
        "Descrição sigilosa",
        Some(case_number),
        None,
    )
    .await?;
    query!(
        "DELETE FROM case_members WHERE firm_id={firm.id} AND legal_case_id={hidden.id} AND user_id={supervised.id}"
    )
    .delete()
    .await?;
    grant_permission(firm.id, supervised.id, "finance.manage").await?;
    app.post(format!("{TITLES}/{hidden_id}/encargos"))
        .acting_as(&supervised)
        .json(json!({"multa_bps":0,"encargos_mode":"nenhum","contratual_monthly_bps":null,"confirm_warning":false}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{hidden_id}/lembretes"))
        .acting_as(&supervised)
        .json(json!({"offsets":[0],"channels":["email"],"timezone":"America/Sao_Paulo"}))
        .await
        .assert_status(404);
    let restricted = app.get("/erp/financeiro/inadimplencia").acting_as(&supervised).await;
    let restricted_page = restricted.assert_ok().assert_inertia();
    assert!(restricted.text().contains("Processo restrito"));
    assert!(!restricted.text().contains(case_number));
    assert!(!restricted.text().contains("Parte contrária sigilosa"));
    assert!(!restricted.text().contains("Cliente Confidencial"));
    let masked = restricted_page.page().props["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["description"] == "Processo restrito")
        .unwrap();
    assert!(masked.get("title_id").is_none());
    assert!(masked.get("contact_id").is_none());
    assert!(masked.get("legal_case_id").is_none());
    assert!(
        finance_collection::aging(firm.id, date("2027-03-10"))
            .await?
            .iter()
            .any(|row| row.title_id == Some(hidden_id))
    );
    Ok(())
}

#[laravel::test]
async fn charge_configuration_preview_and_audit_metadata_are_enforced(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup(&app).await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let title_id = title(
        firm.id,
        &admin,
        "receber",
        fees,
        1_000_000,
        "2027-01-01",
        None,
        None,
        "Honorários",
        Some("DOC-48"),
        None,
    )
    .await?;
    for (series, month, rate) in [
        ("ipca", "2027-01-01", 12_000),
        ("ipca", "2027-02-01", 0),
        ("ipca", "2027-03-01", 0),
        ("taxa_legal", "2027-01-01", 9_000),
        ("taxa_legal", "2027-02-01", 9_000),
        ("taxa_legal", "2027-03-01", 0),
    ] {
        finance_collection::save_index(firm.id, None, series, month, rate, admin.id).await?;
    }
    app.post("/erp/financeiro/indices")
        .acting_as(&admin)
        .json(json!({"series":"taxa_legal","month":"2027-04-01","rate_ppm":"-123"}))
        .await
        .assert_redirect();
    app.post(format!("{TITLES}/{title_id}/encargos"))
        .acting_as(&admin)
        .json(json!({"multa_bps":1001,"encargos_mode":"legal","contratual_monthly_bps":null,"confirm_warning":false}))
        .await
        .assert_status(422);
    app.post(format!("{TITLES}/{title_id}/encargos"))
        .acting_as(&admin)
        .json(json!({"multa_bps":1001,"encargos_mode":"legal","contratual_monthly_bps":null,"confirm_warning":true}))
        .await
        .assert_redirect();
    app.post(format!("{TITLES}/{title_id}/encargos"))
        .acting_as(&admin)
        .json(json!({"multa_bps":2001,"encargos_mode":"legal","contratual_monthly_bps":null,"confirm_warning":false}))
        .await
        .assert_status(422);
    app.post(format!("{TITLES}/{title_id}/encargos"))
        .acting_as(&admin)
        .json(json!({"multa_bps":2001,"encargos_mode":"legal","contratual_monthly_bps":null,"confirm_warning":true}))
        .await
        .assert_redirect();
    app.post(format!("{TITLES}/{title_id}/encargos"))
        .acting_as(&admin)
        .json(json!({"multa_bps":10001,"encargos_mode":"nenhum","contratual_monthly_bps":null,"confirm_warning":true}))
        .await
        .assert_status(422);
    finance_collection::save_charges(firm.id, title_id, 0, "legal", None, true, admin.id).await?;

    let preview = app
        .get(format!(
            "{TITLES}/{title_id}/encargos?paid_on=2027-03-01&principal_cents=1000000"
        ))
        .acting_as(&admin)
        .await;
    preview.assert_ok();
    assert!(preview.text().contains("\"extra_cents\":\"30216\""));
    let titles_page = app.get(format!("{TITLES}?kind=receber")).acting_as(&admin).await;
    assert!(
        titles_page
            .text()
            .contains("Protesto de faturas, duplicatas e inscrição em cadastros de inadimplentes são vedados")
    );
    let page = titles_page.assert_ok().assert_inertia();
    assert!(page.prop("charge_previews.0.extra_cents").is_some());

    let audit = query!("SELECT action,metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={title_id} AND action='finance.title.charges_saved'")
        .select_one_as::<(String, serde_json::Value)>()
        .await?
        .unwrap();
    assert_eq!(audit, ("finance.title.charges_saved".into(), json!({"kind":"receber"})));
    let index_audit = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.economic_index.saved' ORDER BY id LIMIT 1")
        .scalar::<serde_json::Value>()
        .await?
        .unwrap();
    assert_eq!(index_audit, json!({"kind":"ipca"}));
    Ok(())
}

#[laravel::test]
async fn reminders_schedule_slots_create_safe_outbox_and_idempotent_tasks(app: Application) -> laravel::Result<()> {
    let (firm, admin, supervised, _) = setup(&app).await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    query!("UPDATE firms SET phone='+551133334444' WHERE id={firm.id}")
        .update()
        .await?;
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let contact_id = contact(firm.id, "Cliente Cobrança", true, true).await?;
    let title_id = title(
        firm.id,
        &admin,
        "receber",
        fees,
        50_000,
        "2027-02-08",
        Some(contact_id),
        None,
        "Fatura de honorários",
        Some("DOC-48"),
        None,
    )
    .await?;
    let settlement_account = account(firm.id, &admin, "Conta cobrança parcial").await?;
    finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id: settlement_account,
            principal_cents: 10_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-02-09",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let no_contact_title = title(
        firm.id,
        &admin,
        "receber",
        fees,
        12_000,
        "2027-02-08",
        None,
        None,
        "Sem contato associado",
        None,
        None,
    )
    .await?;
    let custom_schedule_contact = contact(firm.id, "Cliente Agenda Customizada", true, false).await?;
    let custom_schedule_title = title(
        firm.id,
        &admin,
        "receber",
        fees,
        12_000,
        "2027-03-10",
        Some(custom_schedule_contact),
        None,
        "Agenda customizada",
        None,
        None,
    )
    .await?;
    finance_collection::save_reminders(
        firm.id,
        custom_schedule_title,
        &[-30],
        &["email".to_owned()],
        "America/Sao_Paulo",
        admin.id,
    )
    .await?;
    let defaults = query!("SELECT count(*) FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert_eq!(defaults, 10);
    let offsets = [-2, 3, 7, 15, 30];
    let channels = vec!["email".to_owned()];
    assert!(
        finance_collection::save_reminders(
            firm.id,
            title_id,
            &[0, 1, 2, 3, 4, 5],
            &channels,
            "America/Sao_Paulo",
            admin.id
        )
        .await
        .is_err()
    );
    assert!(
        finance_collection::save_reminders(firm.id, title_id, &[3, 3], &channels, "America/Sao_Paulo", admin.id)
            .await
            .is_err()
    );
    assert!(
        finance_collection::save_reminders(firm.id, title_id, &[31], &channels, "America/Sao_Paulo", admin.id)
            .await
            .is_err()
    );
    finance_collection::save_reminders(firm.id, title_id, &offsets, &channels, "America/Sao_Paulo", admin.id).await?;
    let reminder_audit = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={title_id} AND action='finance.collection_reminders.saved'")
        .scalar::<serde_json::Value>()
        .await?
        .unwrap();
    assert_eq!(reminder_audit, json!({"kind":"receber"}));

    let weekend_contact = contact(firm.id, "Cliente Fim Semana", true, false).await?;
    let weekend_title = title(
        firm.id,
        &admin,
        "receber",
        fees,
        100,
        "2027-03-06",
        Some(weekend_contact),
        None,
        "Fim de semana",
        None,
        None,
    )
    .await?;
    finance_collection::save_reminders(firm.id, weekend_title, &[0], &channels, "America/Sao_Paulo", admin.id).await?;
    let weekend_slot = query!("SELECT (scheduled_at AT TIME ZONE 'America/Sao_Paulo')::text FROM collection_reminders WHERE firm_id={firm.id} AND title_id={weekend_title} AND offset_days=0 AND channel='email'")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(weekend_slot.starts_with("2027-03-08 09:00:00"));

    let remote_timezone_contact = contact(firm.id, "Cliente Fuso Remoto", true, false).await?;
    let remote_timezone_title = title(
        firm.id,
        &admin,
        "receber",
        fees,
        100,
        "2027-03-10",
        Some(remote_timezone_contact),
        None,
        "Fuso remoto",
        None,
        None,
    )
    .await?;
    finance_collection::save_reminders(
        firm.id,
        remote_timezone_title,
        &[0],
        &channels,
        "America/Los_Angeles",
        admin.id,
    )
    .await?;
    let remote_timezone_slot = query!("SELECT (scheduled_at AT TIME ZONE 'America/Los_Angeles')::text FROM collection_reminders WHERE firm_id={firm.id} AND title_id={remote_timezone_title} AND offset_days=0 AND channel='email'")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(remote_timezone_slot.starts_with("2027-03-10 09:00:00"));

    let holiday_contact = contact(firm.id, "Cliente Feriado", true, false).await?;
    let holiday_title = title(
        firm.id,
        &admin,
        "receber",
        fees,
        100,
        "2027-01-01",
        Some(holiday_contact),
        None,
        "Feriado",
        None,
        None,
    )
    .await?;
    finance_collection::save_reminders(firm.id, holiday_title, &[0], &channels, "America/Sao_Paulo", admin.id).await?;
    let holiday_slot = query!("SELECT (scheduled_at AT TIME ZONE 'America/Sao_Paulo')::text FROM collection_reminders WHERE firm_id={firm.id} AND title_id={holiday_title} AND offset_days=0 AND channel='email'")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(holiday_slot.starts_with("2027-01-04 09:00:00"));

    let case_number = "4000001-11.2027.8.26.0100";
    let mut sealed_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso fechado confidencial",
        case_number: Some(case_number.to_owned()),
        subject: Some("Objeto que não pode ser enviado".to_owned()),
        opposing_party: Some("Parte contrária confidencial".to_owned()),
        responsible_user_id: Some(supervised.id),
    })
    .await?;
    sealed_case.seal(admin.id).await?;
    let private_contact = contact(firm.id, "Cliente Sigiloso", true, false).await?;
    let case_title = title(
        firm.id,
        &admin,
        "receber",
        fees,
        75_000,
        "2027-02-08",
        Some(private_contact),
        Some(sealed_case.id),
        case_number,
        Some(case_number),
        None,
    )
    .await?;
    finance_collection::save_reminders(firm.id, case_title, &[0], &channels, "America/Sao_Paulo", admin.id).await?;
    finance_collection::save_reminders(
        firm.id,
        no_contact_title,
        &[0],
        &channels,
        "America/Sao_Paulo",
        admin.id,
    )
    .await?;

    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_eq!(
        query!("SELECT count(*) FROM tasks WHERE firm_id={firm.id} AND collection_title_id={custom_schedule_title}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    assert_eq!(
        query!("SELECT status FROM collection_reminders WHERE firm_id={firm.id} AND title_id={no_contact_title} AND channel='email'")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("sem_destinatario")
    );
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={no_contact_title}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    let outbox = query!("SELECT title_id,contact_id,channel,subject,body,status FROM collection_outbox WHERE firm_id={firm.id} AND title_id={case_title}")
        .select_one_as::<(i64,i64,String,String,String,String)>()
        .await?
        .unwrap();
    assert_eq!(
        (outbox.0, outbox.1, outbox.2.as_str(), outbox.5.as_str()),
        (case_title, private_contact, "email", "pendente")
    );
    assert!(outbox.3.contains(&case_title.to_string()));
    assert!(outbox.3.contains("Ref. 02/2027"));
    assert!(outbox.4.contains(&firm.name));
    assert!(!outbox.3.contains(case_number) && !outbox.4.contains(case_number));
    assert!(!outbox.4.contains("Objeto que não pode ser enviado"));
    assert!(!outbox.4.contains("Parte contrária confidencial"));
    let partial_body =
        query!("SELECT body FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id} LIMIT 1")
            .scalar::<String>()
            .await?
            .unwrap();
    assert!(partial_body.contains("R$ 400,00"));
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        5
    );
    let old_reminder = query!("SELECT id FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id} AND active=true ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    finance_collection::save_reminders(firm.id, title_id, &offsets, &channels, "America/Sao_Paulo", admin.id).await?;
    assert_eq!(
        query!("SELECT active FROM collection_reminders WHERE firm_id={firm.id} AND id={old_reminder}")
            .scalar::<bool>()
            .await?,
        Some(false)
    );
    assert_eq!(
        query!(
            "SELECT count(*) FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id} AND active=true"
        )
        .scalar::<i64>()
        .await?
        .unwrap(),
        5
    );
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        10
    );
    assert_eq!(query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id} AND status='pendente'").scalar::<i64>().await?.unwrap(), 5);
    assert_eq!(
        query!(
            "SELECT count(*) FROM tasks WHERE firm_id={firm.id} AND collection_title_id IN ({title_id},{case_title},{no_contact_title})"
        )
        .scalar::<i64>()
        .await?
        .unwrap(),
        2
    );
    assert_eq!(
        query!("SELECT count(*) FROM tasks WHERE firm_id={firm.id} AND collection_title_id={title_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    let lawyer_assignee =
        query!("SELECT assignee_id FROM tasks WHERE firm_id={firm.id} AND collection_title_id={case_title}")
            .scalar::<Option<i64>>()
            .await?
            .unwrap();
    let no_contact_assignee =
        query!("SELECT assignee_id FROM tasks WHERE firm_id={firm.id} AND collection_title_id={no_contact_title}")
            .scalar::<Option<i64>>()
            .await?
            .unwrap();
    assert!(no_contact_assignee.is_some());
    assert_eq!(lawyer_assignee, Some(supervised.id));
    assert_eq!(
        Task::query()
            .filter(Task::collection_title_id.eq(case_title))
            .count()
            .await?,
        1
    );
    app.travel_to("2027-03-17T12:01:00Z".parse::<Timestamp>()?);
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_eq!(
        query!("SELECT count(*) FROM tasks WHERE firm_id={firm.id} AND collection_title_id={custom_schedule_title}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    app.travel_to("2027-04-09T12:01:00Z".parse::<Timestamp>()?);
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let escalation = query!(
        "SELECT title,due_on::text FROM tasks WHERE firm_id={firm.id} AND collection_title_id={custom_schedule_title}"
    )
    .select_one_as::<(String, String)>()
    .await?
    .unwrap();
    assert_eq!(
        escalation,
        ("Cobrança: título vencido há 30 dias".into(), "2027-04-09".into())
    );
    Ok(())
}

#[laravel::test]
async fn outbox_references_only_title_ids_and_skips_nonclient_or_missing_recipients(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup(&app).await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let client_id = contact(firm.id, "Cliente Teste Seguro", true, false).await?;
    let docs = [
        "00000011120258000000",
        "Processo 4000001-11.2027.8.26.0100",
        "Parte contrária: Fulano de Tal",
    ];
    let mut title_ids = Vec::new();
    for (index, document) in docs.iter().enumerate() {
        let title_id = title(
            firm.id,
            &admin,
            "receber",
            fees,
            12_345,
            "2027-03-01",
            Some(client_id),
            None,
            &format!("Título de teste {index}"),
            Some(document),
            None,
        )
        .await?;
        finance_collection::save_reminders(
            firm.id,
            title_id,
            &[0],
            &["email".to_owned()],
            "America/Sao_Paulo",
            admin.id,
        )
        .await?;
        title_ids.push(title_id);
    }

    let lead_id = contact(firm.id, "Prospecto sem cobrança", true, false).await?;
    query!("UPDATE contacts SET contact_type='lead' WHERE firm_id={firm.id} AND id={lead_id}")
        .update()
        .await?;
    let lead_title = title(
        firm.id,
        &admin,
        "receber",
        fees,
        10_000,
        "2027-03-01",
        Some(lead_id),
        None,
        "Título de prospecto",
        Some("DOC-LEAD"),
        None,
    )
    .await?;
    finance_collection::save_reminders(
        firm.id,
        lead_title,
        &[0],
        &["email".to_owned()],
        "America/Sao_Paulo",
        admin.id,
    )
    .await?;

    let missing_channel_id = contact(firm.id, "Cliente sem WhatsApp", true, false).await?;
    let missing_channel_title = title(
        firm.id,
        &admin,
        "receber",
        fees,
        10_000,
        "2027-03-01",
        Some(missing_channel_id),
        None,
        "Título sem telefone",
        Some("DOC-NO-PHONE"),
        None,
    )
    .await?;
    finance_collection::save_reminders(
        firm.id,
        missing_channel_title,
        &[0],
        &["whatsapp".to_owned()],
        "America/Sao_Paulo",
        admin.id,
    )
    .await?;

    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(SweepCollectionReminders).await.assert_succeeded();
    for (title_id, document) in title_ids.iter().zip(docs) {
        let (subject, body) =
            query!("SELECT subject,body FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id}")
                .select_one_as::<(String, String)>()
                .await?
                .unwrap();
        assert!(subject.contains(&format!("Título nº {title_id}")));
        assert!(body.contains(&format!("Título nº {title_id}")));
        assert!(!subject.contains(document));
        assert!(!body.contains(document));
    }
    for (title_id, channel) in [(lead_title, "email"), (missing_channel_title, "whatsapp")] {
        assert_eq!(
            query!("SELECT status FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id} AND channel={channel}")
                .scalar::<String>()
                .await?
                .as_deref(),
            Some("sem_destinatario")
        );
        assert_eq!(
            query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id}")
                .scalar::<i64>()
                .await?
                .unwrap(),
            0
        );
    }
    Ok(())
}

#[laravel::test]
async fn paid_and_cancelled_titles_stop_reminders_and_cancel_queued_outbox(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup(&app).await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let contact_id = contact(firm.id, "Cliente Quitado", true, false).await?;
    let account_id = account(firm.id, &admin, "Conta baixa").await?;
    let paid = title(
        firm.id,
        &admin,
        "receber",
        fees,
        10_000,
        "2027-03-01",
        Some(contact_id),
        None,
        "Quitado",
        None,
        Some(account_id),
    )
    .await?;
    let channels = vec!["email".to_owned()];
    finance_collection::save_reminders(firm.id, paid, &[0], &channels, "America/Sao_Paulo", admin.id).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_eq!(
        query!("SELECT status FROM collection_outbox WHERE firm_id={firm.id} AND title_id={paid}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("pendente")
    );
    finance::settle_title(
        firm.id,
        paid,
        finance::NewSettlement {
            account_id,
            principal_cents: 10_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-10",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        query!("SELECT status FROM collection_outbox WHERE firm_id={firm.id} AND title_id={paid}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelado")
    );

    let contact_cancelled = contact(firm.id, "Cliente Cancelado", true, false).await?;
    let cancelled = title(
        firm.id,
        &admin,
        "receber",
        fees,
        10_000,
        "2027-03-01",
        Some(contact_cancelled),
        None,
        "Cancelado",
        None,
        None,
    )
    .await?;
    finance_collection::save_reminders(firm.id, cancelled, &[0], &channels, "America/Sao_Paulo", admin.id).await?;
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_eq!(
        query!("SELECT status FROM collection_outbox WHERE firm_id={firm.id} AND title_id={cancelled}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("pendente")
    );
    finance::cancel_title(firm.id, cancelled, "Cancelamento de teste", admin.id).await?;
    assert_eq!(
        query!("SELECT status FROM collection_outbox WHERE firm_id={firm.id} AND title_id={cancelled}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelado")
    );
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_eq!(
        query!("SELECT status FROM collection_outbox WHERE firm_id={firm.id} AND title_id={paid}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelado")
    );
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={cancelled}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        1
    );
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={paid}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("quitado")
    );
    Ok(())
}

#[laravel::test]
async fn undoing_a_full_settlement_reactivates_future_unsent_reminders(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup(&app).await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let contact_id = contact(firm.id, "Cliente que reabriu", true, false).await?;
    let title_id = title(
        firm.id,
        &admin,
        "receber",
        fees,
        10_000,
        "2027-03-20",
        Some(contact_id),
        None,
        "Título reaberto",
        None,
        Some(account(firm.id, &admin, "Conta reabertura").await?),
    )
    .await?;
    finance_collection::save_reminders(
        firm.id,
        title_id,
        &[30],
        &["email".to_owned()],
        "America/Sao_Paulo",
        admin.id,
    )
    .await?;
    let account_id = account(firm.id, &admin, "Conta baixa reabertura").await?;
    finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 10_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-10",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        query!("SELECT active FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<bool>()
            .await?,
        Some(false)
    );
    let settlement_id =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    finance::undo_title_settlement(
        firm.id,
        settlement_id,
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-03-11",
    )
    .await?;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aberto")
    );
    assert_eq!(
        query!("SELECT active FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<bool>()
            .await?,
        Some(true)
    );
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    Ok(())
}

#[laravel::test]
async fn routes_hide_foreign_ids_and_enforce_view_manage_permissions(app: Application) -> laravel::Result<()> {
    let (firm, admin, supervised, collaborator) = setup(&app).await?;
    grant_permission(firm.id, supervised.id, "finance.view").await?;
    let other = create!(Firm::factory() { name: "Outra firma cash flow", slug: "outra-firma-cash-flow" }).await?;
    let foreign_member = query!("INSERT INTO firm_user(firm_id,user_id,profile_id,active) SELECT {other.id},{admin.id},id,true FROM profiles WHERE name='Administrator' RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let foreign_account = account(other.id, &admin, "Conta estrangeira cash flow").await?;
    let foreign_contact = contact(other.id, "Contato estrangeiro", true, false).await?;
    let foreign_title = title(
        other.id,
        &admin,
        "receber",
        category(other.id, "honorarios_contratuais").await?,
        10_000,
        "2027-03-01",
        Some(foreign_contact),
        None,
        "Título estrangeiro",
        None,
        None,
    )
    .await?;
    let _ = foreign_member;
    let foreign_index = finance_collection::save_index(other.id, None, "ipca", "2027-01-01", 0, admin.id).await?;

    app.get(format!(
        "{TITLES}/{foreign_title}/encargos?principal_cents=100&paid_on=2027-03-01"
    ))
    .acting_as(&admin)
    .await
    .assert_status(404);
    app.post("/erp/financeiro/indices")
        .acting_as(&admin)
        .json(json!({"id":foreign_index,"series":"ipca","month":"2027-01-01","rate_ppm":0}))
        .await
        .assert_status(404);
    app.post("/erp/financeiro/indices")
        .acting_as(&admin)
        .json(json!({"id":foreign_index,"series":false,"month":false,"rate_ppm":{}}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{foreign_title}/lembretes"))
        .acting_as(&admin)
        .json(json!({"offsets":[0],"channels":["email"],"timezone":"America/Sao_Paulo"}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{foreign_title}/lembretes"))
        .acting_as(&admin)
        .json(json!({"offsets":"not-an-array","channels":null,"timezone":false}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{foreign_title}/encargos"))
        .acting_as(&admin)
        .json(json!({"multa_bps":"not-an-integer"}))
        .await
        .assert_status(404);

    app.get(format!(
        "/erp/financeiro/fluxo-de-caixa?account_id={foreign_account}&from=invalid&until=invalid"
    ))
    .acting_as(&admin)
    .await
    .assert_status(404);

    app.get("/erp/financeiro/fluxo-de-caixa")
        .acting_as(&collaborator)
        .await
        .assert_status(403);
    app.post("/erp/financeiro/indices")
        .acting_as(&supervised)
        .json(json!({"series":"ipca","month":"2027-01-01","rate_ppm":0}))
        .await
        .assert_status(403);
    grant_permission(firm.id, supervised.id, "finance.manage").await?;
    app.post("/erp/financeiro/indices")
        .acting_as(&supervised)
        .json(json!({"series":"ipca","month":"2027-01-01","rate_ppm":0}))
        .await
        .assert_status(403);
    app.post(format!("{TITLES}/{foreign_title}/encargos"))
        .acting_as(&supervised)
        .json(json!({"multa_bps":0,"encargos_mode":"nenhum","contratual_monthly_bps":null,"confirm_warning":false}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{foreign_title}/lembretes"))
        .acting_as(&supervised)
        .json(json!({"offsets":[0],"channels":["email"],"timezone":"America/Sao_Paulo"}))
        .await
        .assert_status(404);
    let indices_page = app.get("/erp/financeiro/indices").acting_as(&supervised).await;
    indices_page.assert_ok().assert_inertia().equals("can_manage", false);
    Ok(())
}

#[laravel::test]
async fn cash_flow_http_limits_export_parity_and_sensitive_page_headers(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup(&app).await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    let account_id = account(firm.id, &admin, "Conta paridade fluxo").await?;
    let fees = category(firm.id, "honorarios_contratuais").await?;
    entry(firm.id, &admin, account_id, fees, 12_345, "entrada", "2027-03-10").await?;

    app.get("/erp/financeiro/fluxo-de-caixa?from=2026-03-09&until=2027-03-10")
        .acting_as(&admin)
        .await
        .assert_redirect();
    app.get("/erp/financeiro/fluxo-de-caixa?from=2027-03-10&until=2028-03-11")
        .acting_as(&admin)
        .await
        .assert_redirect();
    app.get("/erp/financeiro/fluxo-de-caixa?from=2026-03-10&until=2028-03-10")
        .acting_as(&admin)
        .await
        .assert_ok();

    let path =
        format!("/erp/financeiro/fluxo-de-caixa?from=2027-03-10&until=2027-03-10&grouping=day&account_id={account_id}");
    let page_response = app.get(&path).acting_as(&admin).await;
    page_response
        .assert_ok()
        .assert_header("cache-control", "private, no-store");
    let page = page_response.assert_inertia();
    assert!(page.page().encrypt_history);
    assert_eq!(page.page().props["rows"][0]["realized_in_cents"], "12345");
    assert_eq!(page.page().props["rows"][0]["period"], "2027-03-10");

    let csv = app
        .get(format!(
            "/erp/financeiro/fluxo-de-caixa.csv?from=2027-03-10&until=2027-03-10&grouping=day&account_id={account_id}"
        ))
        .acting_as(&admin)
        .await;
    csv.assert_ok().assert_download("fluxo-de-caixa.csv");
    assert!(csv.text().contains("\"2027-03-10\",\"Realizado\",12345,0,0,0,0,12345"));

    for path in ["/erp/financeiro/inadimplencia", "/erp/financeiro/indices"] {
        let response = app.get(path).acting_as(&admin).await;
        response.assert_ok().assert_header("cache-control", "private, no-store");
        assert!(response.assert_inertia().page().encrypt_history);
    }
    Ok(())
}
