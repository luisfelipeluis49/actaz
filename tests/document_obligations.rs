//! Expiration and obligation alerts (#68, ADR 0067): civil-date arithmetic, alert slots, the idempotent daily sweep,
//! recipients and confidentiality, renewal, snooze bounds, stale-tab guards, erasure coverage and the HTTP surface.
//! No network and no LLM: the sweep is called directly with fixed instants.

use app::models::document_obligation::{KIND_VALIDADE_PROCURACAO, RECURRENCE_MONTHLY, RECURRENCE_YEARLY};
use app::models::{Firm, LegalCase, User};
use app::seeders;
use app::services::document_obligations::{
    self as ob, Closing, NewObligation, add_months_clamped, alert_slot, days_between, occurrence_due_on,
    parse_lead_days,
};
use app::services::export_guard::csv_cell;
use app::services::follow_ups::sao_paulo_date;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan, civil};

const DEFAULT_LEADS: [i64; 4] = [1, 7, 15, 30];

fn date(text: &str) -> civil::Date {
    text.parse().expect("valid civil date")
}

/// 12:00 in São Paulo on the given civil day.
fn noon(day: &str) -> Timestamp {
    format!("{day}T15:00:00Z").parse().expect("valid timestamp")
}

// --- Pure arithmetic ------------------------------------------------------------------------------------------------

#[test]
fn monthly_recurrence_clamps_to_month_end_and_never_drifts() {
    // 31 Jan 2028 + 1 month = 29 Feb 2028 (leap year); the series is anchored on 31 Jan, so the third occurrence is
    // 31 Mar, not 29 Mar.
    assert_eq!(add_months_clamped(date("2028-01-31"), 1), date("2028-02-29"));
    assert_eq!(add_months_clamped(date("2028-01-31"), 2), date("2028-03-31"));
    assert_eq!(add_months_clamped(date("2027-01-31"), 1), date("2027-02-28"));
    assert_eq!(add_months_clamped(date("2027-11-30"), 3), date("2028-02-29"));

    let start = date("2028-01-31");
    assert_eq!(
        occurrence_due_on(start, RECURRENCE_MONTHLY, None, 1, None),
        Some(date("2028-02-29"))
    );
    assert_eq!(
        occurrence_due_on(start, RECURRENCE_MONTHLY, None, 2, None),
        Some(date("2028-03-31"))
    );
    assert_eq!(
        occurrence_due_on(start, RECURRENCE_MONTHLY, None, 3, None),
        Some(date("2028-04-30"))
    );
}

#[test]
fn yearly_recurrence_handles_29_february() {
    // 29 Feb 2028 + 1 year = 28 Feb 2029 (no 29th); back to 29 Feb in 2032, because it is computed from the start.
    let start = date("2028-02-29");
    assert_eq!(
        occurrence_due_on(start, RECURRENCE_YEARLY, None, 1, None),
        Some(date("2029-02-28"))
    );
    assert_eq!(
        occurrence_due_on(start, RECURRENCE_YEARLY, None, 4, None),
        Some(date("2032-02-29"))
    );
    assert_eq!(add_months_clamped(start, 12), date("2029-02-28"));
}

#[test]
fn recurrence_stops_after_its_end_and_custom_days_count_civil_days() {
    let start = date("2027-12-30");
    assert_eq!(
        occurrence_due_on(start, "custom_days", Some(10), 1, None),
        Some(date("2028-01-09"))
    );
    assert_eq!(
        occurrence_due_on(start, "custom_days", Some(10), 2, Some(date("2028-01-15"))),
        None
    );
    assert_eq!(occurrence_due_on(start, "none", None, 1, None), None);
    assert_eq!(occurrence_due_on(start, "custom_days", None, 1, None), None);
}

#[test]
fn day_counts_cross_month_year_and_leap_boundaries() {
    assert_eq!(days_between(date("2027-02-27"), date("2027-03-01")), 2);
    assert_eq!(days_between(date("2028-02-28"), date("2028-03-01")), 2);
    assert_eq!(days_between(date("2027-12-31"), date("2028-01-01")), 1);
    assert_eq!(days_between(date("2028-03-01"), date("2028-02-28")), -2);
}

#[test]
fn only_the_tightest_lead_time_applies() {
    let due = date("2027-03-10");
    assert_eq!(
        alert_slot(due, date("2027-01-01"), &DEFAULT_LEADS),
        None,
        "68 days out: no lead time covers it yet"
    );
    assert_eq!(
        alert_slot(due, date("2027-02-08"), &DEFAULT_LEADS),
        Some(30),
        "30 days out: the 30-day slot"
    );
    assert_eq!(
        alert_slot(due, date("2027-02-20"), &DEFAULT_LEADS),
        Some(30),
        "18 days out: the tightest slot still covering it"
    );
    assert_eq!(
        alert_slot(due, date("2027-02-25"), &DEFAULT_LEADS),
        Some(15),
        "13 days out: 15-day slot"
    );
    assert_eq!(alert_slot(due, date("2027-03-03"), &DEFAULT_LEADS), Some(7));
    assert_eq!(alert_slot(due, date("2027-03-09"), &DEFAULT_LEADS), Some(1));
    assert_eq!(alert_slot(due, date("2027-03-10"), &DEFAULT_LEADS), Some(0));
    // Created five days before the due date: the first (and only) alert is the 7-day one.
    assert_eq!(alert_slot(due, date("2027-03-05"), &[30, 15, 7, 1]), Some(7));
}

#[test]
fn overdue_obligations_alert_once_per_week() {
    let due = date("2027-03-10");
    assert_eq!(alert_slot(due, date("2027-03-11"), &DEFAULT_LEADS), Some(-1));
    assert_eq!(alert_slot(due, date("2027-03-17"), &DEFAULT_LEADS), Some(-1));
    assert_eq!(alert_slot(due, date("2027-03-18"), &DEFAULT_LEADS), Some(-2));
    assert_eq!(alert_slot(due, date("2027-04-14"), &DEFAULT_LEADS), Some(-5));
}

#[test]
fn lead_times_are_validated_and_stored_ascending() {
    assert_eq!(parse_lead_days("30, 15,7,1,7").expect("valid"), vec![1, 7, 15, 30]);
    assert!(parse_lead_days("0").is_err());
    assert!(parse_lead_days("91").is_err());
    assert!(parse_lead_days("abc").is_err());
    assert!(parse_lead_days("").is_err());
    assert!(parse_lead_days("1,2,3,4,5,6,7").is_err());
}

#[test]
fn csv_cells_neutralise_formulas() {
    assert!(
        csv_cell("=HYPERLINK(\"x\")").contains("'=HYPERLINK"),
        "formula cells get a leading quote"
    );
    assert_eq!(csv_cell("Renovação"), "\"Renovação\"", "every cell is quoted");
}

// --- Fixtures -------------------------------------------------------------------------------------------------------

struct Fixture {
    firm: Firm,
    admin: User,
    autonomo: User,
    colaborador: User,
}

async fn user_by_email(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

async fn fixture(app: &Application) -> laravel::Result<Fixture> {
    app.seed(seeders::database).await;
    Ok(Fixture {
        firm: Firm::query()
            .filter(Firm::slug.eq("gammaro-goncalves"))
            .first_or_fail()
            .await?,
        admin: user_by_email("admin@gammarogoncalves.com.br").await?,
        autonomo: user_by_email("autonomo@gammarogoncalves.com.br").await?,
        colaborador: user_by_email("colaborador@gammarogoncalves.com.br").await?,
    })
}

async fn add(
    firm_id: i64,
    actor: &User,
    title: &str,
    due: &str,
    responsible: Option<i64>,
    case: Option<i64>,
) -> laravel::Result<i64> {
    ob::create(
        firm_id,
        actor.id,
        NewObligation {
            kind: KIND_VALIDADE_PROCURACAO,
            title,
            notes: Some("Observação interna"),
            legal_case_id: case,
            contact_id: None,
            vault_document_id: None,
            due_on: date(due),
            recurrence_kind: "none",
            recurrence_interval_days: None,
            recurrence_ends_on: None,
            lead_days: &DEFAULT_LEADS,
            responsible_user_id: responsible,
        },
    )
    .await
}

async fn notifications(user: &User) -> laravel::Result<Vec<(String, String)>> {
    let user_id = user.id;
    db::query!("SELECT title, body FROM in_app_notifications WHERE user_id = {user_id} ORDER BY id")
        .select_as::<(String, String)>()
        .await
}

async fn sweep_at(day: &str) -> laravel::Result<ob::SweepReport> {
    Box::pin(ob::sweep(noon(day))).await
}

async fn set_suspended(firm_id: i64, user: &User) -> laravel::Result<()> {
    let user_id = user.id;
    db::query!(
        "UPDATE firm_user SET active = false, status = 'suspenso' WHERE firm_id = {firm_id} AND user_id = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}

// --- Sweep ----------------------------------------------------------------------------------------------------------

#[laravel::test]
async fn the_sweep_sends_each_slot_once_and_a_retry_sends_nothing(app: Application) -> laravel::Result<()> {
    let fx = fixture(&app).await?;
    let id = add(
        fx.firm.id,
        &fx.admin,
        "Procuração do cliente Silva",
        "2027-03-10",
        Some(fx.autonomo.id),
        None,
    )
    .await?;

    // Seven days before: the 7-day slot.
    let first = sweep_at("2027-03-03").await?;
    assert_eq!(first.claimed, 1);
    let retry = sweep_at("2027-03-03").await?;
    assert_eq!(retry.claimed, 0, "a second run finds the claim");
    assert_eq!(retry.notified, 0);
    assert_eq!(notifications(&fx.autonomo).await?.len(), 1);

    // The 1-day slot is a new claim on a later day.
    sweep_at("2027-03-09").await?;
    assert_eq!(notifications(&fx.autonomo).await?.len(), 2);
    assert!(id > 0);
    Ok(())
}

#[laravel::test]
async fn a_claim_taken_by_another_worker_blocks_the_send(app: Application) -> laravel::Result<()> {
    let fx = fixture(&app).await?;
    let id = add(
        fx.firm.id,
        &fx.admin,
        "Certidão trabalhista",
        "2027-03-10",
        Some(fx.autonomo.id),
        None,
    )
    .await?;
    let firm_id = fx.firm.id;
    let due = date("2027-03-10");
    // The other worker already claimed the 7-day slot of this occurrence.
    db::query!(
        "INSERT INTO document_obligation_alerts (firm_id, obligation_id, due_on, slot, recipient_count)
            VALUES ({firm_id}, {id}, {due}, 7, 1)"
    )
    .statement()
    .await?;

    let report = sweep_at("2027-03-03").await?;
    assert_eq!(report.claimed, 0);
    assert!(notifications(&fx.autonomo).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn overdue_alerts_repeat_weekly_until_closed(app: Application) -> laravel::Result<()> {
    let fx = fixture(&app).await?;
    add(
        fx.firm.id,
        &fx.admin,
        "Entrega de declaração",
        "2027-03-10",
        Some(fx.autonomo.id),
        None,
    )
    .await?;

    assert_eq!(sweep_at("2027-03-11").await?.claimed, 1, "first overdue day");
    assert_eq!(sweep_at("2027-03-17").await?.claimed, 0, "same week");
    assert_eq!(sweep_at("2027-03-18").await?.claimed, 1, "the second week");
    assert_eq!(notifications(&fx.autonomo).await?.len(), 2);
    Ok(())
}

#[laravel::test]
async fn notifications_never_carry_the_title_or_notes(app: Application) -> laravel::Result<()> {
    let fx = fixture(&app).await?;
    add(
        fx.firm.id,
        &fx.admin,
        "Segredo da procuração XPTO",
        "2027-03-10",
        Some(fx.autonomo.id),
        None,
    )
    .await?;
    sweep_at("2027-03-09").await?;
    let rows = notifications(&fx.autonomo).await?;
    assert_eq!(rows.len(), 1);
    for (title, body) in rows {
        assert!(!title.contains("XPTO") && !body.contains("XPTO"));
        assert!(!body.contains("Observação interna"));
        assert!(body.contains("10/03/2027"));
    }
    Ok(())
}

#[laravel::test]
async fn a_suspended_responsible_member_hands_the_alert_to_the_admins(app: Application) -> laravel::Result<()> {
    let fx = fixture(&app).await?;
    add(
        fx.firm.id,
        &fx.admin,
        "Licença municipal",
        "2027-03-10",
        Some(fx.colaborador.id),
        None,
    )
    .await?;
    set_suspended(fx.firm.id, &fx.colaborador).await?;

    sweep_at("2027-03-09").await?;
    assert!(
        notifications(&fx.colaborador).await?.is_empty(),
        "a suspended member is never notified"
    );
    let admin_rows = notifications(&fx.admin).await?;
    assert_eq!(admin_rows.len(), 1);
    assert!(admin_rows[0].0.starts_with("Vencimento sem responsável ativo"));
    Ok(())
}

#[laravel::test]
async fn members_who_cannot_see_a_sigiloso_case_are_not_notified(app: Application) -> laravel::Result<()> {
    let fx = fixture(&app).await?;
    let sealed = create!(LegalCase::factory() {
        firm_id: fx.firm.id,
        title: "Processo sigiloso de teste",
        is_sealed: true,
        strict_seal: true,
        responsible_user_id: Some(fx.autonomo.id),
    })
    .await?;
    add(
        fx.firm.id,
        &fx.admin,
        "Obrigação do processo sigiloso",
        "2027-03-10",
        Some(fx.autonomo.id),
        Some(sealed.id),
    )
    .await?;

    sweep_at("2027-03-09").await?;
    for user in [&fx.autonomo, &fx.colaborador] {
        for (title, body) in notifications(user).await? {
            assert!(!title.contains("sigiloso") && !body.contains("sigiloso"));
        }
    }
    assert!(notifications(&fx.autonomo).await?.is_empty());
    Ok(())
}

// --- Lifecycle ------------------------------------------------------------------------------------------------------

#[laravel::test]
async fn renewal_creates_the_next_occurrence_without_drift(app: Application) -> laravel::Result<()> {
    let fx = fixture(&app).await?;
    let firm_id = fx.firm.id;
    let id = ob::create(
        firm_id,
        fx.admin.id,
        NewObligation {
            kind: "renovacao_contrato",
            title: "Aluguel do escritório",
            notes: None,
            legal_case_id: None,
            contact_id: None,
            vault_document_id: None,
            due_on: date("2028-01-31"),
            recurrence_kind: RECURRENCE_MONTHLY,
            recurrence_interval_days: None,
            recurrence_ends_on: None,
            lead_days: &DEFAULT_LEADS,
            responsible_user_id: None,
        },
    )
    .await?;

    let second = ob::close(firm_id, fx.admin.id, id, 1, Closing::Renovada, None, None)
        .await?
        .expect("a successor");
    let third = ob::close(firm_id, fx.admin.id, second, 1, Closing::Renovada, None, None)
        .await?
        .expect("a successor");
    let due = db::query!("SELECT due_on::text FROM document_obligations WHERE firm_id = {firm_id} AND id = {third}")
        .scalar::<String>()
        .await?;
    assert_eq!(due.as_deref(), Some("2028-03-31"));
    Ok(())
}

#[laravel::test]
async fn one_off_renewal_needs_a_date_and_terminal_replays_are_rejected(app: Application) -> laravel::Result<()> {
    let fx = fixture(&app).await?;
    let firm_id = fx.firm.id;
    let id = add(
        firm_id,
        &fx.admin,
        "Renovar contrato de parceria",
        "2027-03-10",
        None,
        None,
    )
    .await?;

    assert!(
        ob::close(firm_id, fx.admin.id, id, 1, Closing::Renovada, None, None)
            .await
            .is_err()
    );
    assert!(
        ob::close(
            firm_id,
            fx.admin.id,
            id,
            1,
            Closing::Renovada,
            None,
            Some(date("2028-03-10"))
        )
        .await
        .is_ok()
    );
    // A replay on a closed row is rejected, not applied twice.
    assert!(
        ob::close(firm_id, fx.admin.id, id, 2, Closing::Cumprida, None, None)
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn stale_tabs_and_snooze_bounds_are_enforced(app: Application) -> laravel::Result<()> {
    let fx = fixture(&app).await?;
    let firm_id = fx.firm.id;
    let id = add(firm_id, &fx.admin, "Certidão de regularidade", "2027-03-10", None, None).await?;

    assert!(
        ob::close(firm_id, fx.admin.id, id, 99, Closing::Cumprida, None, None)
            .await
            .is_err(),
        "stale revision"
    );
    assert!(
        ob::close(firm_id, fx.admin.id, id, 1, Closing::Cancelada, None, None)
            .await
            .is_err(),
        "cancel needs a reason"
    );
    assert!(
        ob::reassign(firm_id, fx.admin.id, id, 1, fx.colaborador.id)
            .await
            .is_ok()
    );

    let today = sao_paulo_date(laravel::now().timestamp())?;
    let too_far = today.checked_add(15_i64.days()).expect("date");
    assert!(
        ob::snooze(firm_id, fx.admin.id, id, 2, too_far, "Aguardando cartório")
            .await
            .is_err()
    );
    assert!(
        ob::snooze(
            firm_id,
            fx.admin.id,
            id,
            2,
            today.checked_add(3_i64.days()).expect("date"),
            ""
        )
        .await
        .is_err()
    );
    assert!(
        ob::snooze(
            firm_id,
            fx.admin.id,
            id,
            2,
            today.checked_add(3_i64.days()).expect("date"),
            "Aguardando cartório"
        )
        .await
        .is_ok()
    );
    // A snooze with a stale revision is refused.
    assert!(
        ob::snooze(
            firm_id,
            fx.admin.id,
            id,
            2,
            today.checked_add(3_i64.days()).expect("date"),
            "x"
        )
        .await
        .is_err()
    );
    Ok(())
}

// --- Confidentiality, tenancy and erasure ---------------------------------------------------------------------------

#[laravel::test]
async fn visibility_is_firm_scoped_and_hides_sealed_case_rows(app: Application) -> laravel::Result<()> {
    let fx = fixture(&app).await?;
    let foreign = create!(Firm::factory() {}).await?;
    add(
        foreign.id,
        &fx.admin,
        "Obrigação de outra firma",
        "2027-03-10",
        None,
        None,
    )
    .await?;
    let sealed = create!(LegalCase::factory() {
        firm_id: fx.firm.id,
        title: "Caso sigiloso de visibilidade",
        is_sealed: true,
        strict_seal: true,
        responsible_user_id: Some(fx.autonomo.id),
    })
    .await?;
    add(
        fx.firm.id,
        &fx.admin,
        "Ligada ao caso sigiloso",
        "2027-03-10",
        Some(fx.autonomo.id),
        Some(sealed.id),
    )
    .await?;
    add(fx.firm.id, &fx.admin, "Obrigação da firma", "2027-03-12", None, None).await?;

    let seen_by_autonomo: Vec<String> = ob::views_for(&fx.autonomo, fx.firm.id)
        .await?
        .into_iter()
        .map(|v| v.title)
        .collect();
    assert_eq!(seen_by_autonomo, vec!["Obrigação da firma".to_string()]);
    let seen_by_admin: Vec<String> = ob::views_for(&fx.admin, fx.firm.id)
        .await?
        .into_iter()
        .map(|v| v.title)
        .collect();
    assert!(seen_by_admin.contains(&"Ligada ao caso sigiloso".to_string()));
    assert!(!seen_by_admin.contains(&"Obrigação de outra firma".to_string()));
    Ok(())
}

#[laravel::test]
async fn key_rotation_keeps_titles_encrypted_at_rest(app: Application) -> laravel::Result<()> {
    let fx = fixture(&app).await?;
    let id = add(
        fx.firm.id,
        &fx.admin,
        "Título sensível do vencimento",
        "2027-03-10",
        None,
        None,
    )
    .await?;
    let raw = db::query!("SELECT title_encrypted FROM document_obligations WHERE id = {id}")
        .scalar::<String>()
        .await?
        .unwrap_or_default();
    assert!(!raw.contains("Título sensível"), "titles are stored encrypted");
    ob::rotate_encrypted_fields().await?;
    let views = ob::views_for(&fx.admin, fx.firm.id).await?;
    assert!(views.iter().any(|v| v.title == "Título sensível do vencimento"));
    Ok(())
}

// --- HTTP -----------------------------------------------------------------------------------------------------------

fn create_form(title: &str, due: &str) -> [(&'static str, String); 9] {
    [
        ("kind", KIND_VALIDADE_PROCURACAO.to_string()),
        ("title", title.to_string()),
        ("notes", String::new()),
        ("due_on", due.to_string()),
        ("recurrence_kind", "none".to_string()),
        ("recurrence_interval_days", String::new()),
        ("recurrence_ends_on", String::new()),
        ("lead_days", "30,15,7,1".to_string()),
        ("legal_case_id", String::new()),
    ]
}

#[laravel::test]
async fn the_page_needs_membership_and_creation_needs_the_permission(app: Application) -> laravel::Result<()> {
    let fx = fixture(&app).await?;
    let outsider = create!(User::factory() {
        name: "Sem vínculo",
        email: "sem-vinculo-68@example.com",
    })
    .await?;

    app.get("/erp/juridico/vencimentos").await.assert_redirect();
    app.get("/erp/juridico/vencimentos")
        .acting_as(&outsider)
        .await
        .assert_forbidden();
    app.post("/erp/juridico/vencimentos")
        .acting_as(&fx.colaborador)
        .form(create_form("Procuração", "2027-03-10"))
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn an_administrator_creates_lists_and_exports_obligations(app: Application) -> laravel::Result<()> {
    let fx = fixture(&app).await?;
    app.post("/erp/juridico/vencimentos")
        .acting_as(&fx.admin)
        .form(create_form("=HYPERLINK(\"x\")", "2027-03-10"))
        .await
        .assert_redirect();

    app.get("/erp/juridico/vencimentos")
        .acting_as(&fx.admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Vencimentos/Index")
        .satisfies("rows", |rows: Vec<serde_json::Value>| rows.len() == 1);

    app.get("/erp/juridico/vencimentos/exportar.csv")
        .acting_as(&fx.admin)
        .await
        .assert_ok()
        .assert_header_contains("content-type", "text/csv")
        .assert_header("cache-control", "private, no-store");
    Ok(())
}

#[laravel::test]
async fn foreign_items_are_404_and_stale_tabs_get_409(app: Application) -> laravel::Result<()> {
    let fx = fixture(&app).await?;
    let foreign = create!(Firm::factory() {}).await?;
    let foreign_id = add(foreign.id, &fx.admin, "Outra firma", "2027-03-10", None, None).await?;
    let own_id = add(
        fx.firm.id,
        &fx.admin,
        "Própria firma",
        "2027-03-10",
        Some(fx.admin.id),
        None,
    )
    .await?;

    app.post(format!("/erp/juridico/vencimentos/{foreign_id}/acao"))
        .acting_as(&fx.admin)
        .form([
            ("action", "cumprida"),
            ("revision", "1"),
            ("reason", ""),
            ("next_due_on", ""),
        ])
        .await
        .assert_not_found();

    app.post(format!("/erp/juridico/vencimentos/{own_id}/acao"))
        .acting_as(&fx.admin)
        .form([
            ("action", "cumprida"),
            ("revision", "99"),
            ("reason", ""),
            ("next_due_on", ""),
        ])
        .await
        .assert_status(409);
    Ok(())
}
