use super::support::{hearing, only_deadline, preset_form, world};
use app::models::{ActivityLog, Deadline, LegalCase};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::civil::date;

// --- F4: presets counted back from a hearing ---------------------------------------------------------------------
#[laravel::test]
async fn an_instruction_hearing_creates_the_art_477_report_deadline(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    // Thu 18/03/2027 at 14h in São Paulo.
    let instruction = hearing(w.firm_a.id, w.case_a.id, "instruction", "2027-03-18T17:00:00Z").await;

    app.post(format!("/erp/juridico/audiencias/{}/prazos", instruction.id))
        .acting_as(&w.admin)
        .form(preset_form("art_477_caput", "Perito: protocolo do laudo"))
        .await
        .assert_redirect()
        .assert_session_has("status", "Prazo da audiência cadastrado.");

    // Art. 477 caput, 20 business days before Thu 18/03/2027 at the TJSP (hearing day excluded): 17, 16, 15 (3),
    // 12, 11, 10, 09, 08 (8), 05, 04, 03, 02, 01 (13), Feb 26, 25, 24, 23, 22 (18), Fri 19 (19), Thu 18/02/2027 (20).
    // Internal target 2 business days earlier: Wed 17 (1), Tue 16/02/2027 (2).
    let deadline = only_deadline(w.case_a.id).await;
    assert_eq!(deadline.title, "Perito: protocolo do laudo (Art. 477, caput, CPC)");
    assert_eq!(
        deadline.trigger_kind,
        Some(app::support::deadlines::TriggerKind::BackwardFromEvent)
    );
    assert_eq!(deadline.trigger_date, Some(date(2027, 3, 18)));
    assert_eq!(deadline.fatal_deadline, date(2027, 2, 18));
    assert_eq!(deadline.soft_deadline, date(2027, 2, 16));
    assert_eq!(deadline.length, Some(20));
    let calculation = deadline.calculation.clone().expect("calculation");
    assert_eq!(calculation["rule_version"], app::support::deadlines::RULE_VERSION);

    app.assert_database_has(
        "activity_log",
        json!({
            "action": "hearing.deadline_created",
            "subject_id": instruction.id,
            "metadata": {
                "legal_case_id": w.case_a.id,
                "deadline_id": deadline.id,
                "rule": "art_477_caput",
                "legal_basis": "Art. 477, caput, CPC",
            },
        }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn the_art_334_deadline_skips_the_recess_backwards(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    // Thu 28/01/2027 at 10h in São Paulo.
    let conciliation = hearing(w.firm_a.id, w.case_a.id, "conciliation", "2027-01-28T13:00:00Z").await;

    app.post(format!("/erp/juridico/audiencias/{}/prazos", conciliation.id))
        .acting_as(&w.admin)
        .form(preset_form("art_334_5", "Réu: desinteresse na autocomposição"))
        .await
        .assert_redirect();

    // Art. 334 §5º, 10 business days before Thu 28/01/2027, TJSP (no unit, so no city holiday): Wed 27 (1), Tue 26
    // (2), Mon 25 (3), Fri 22 (4), Thu 21 (5); 20/01 back to 20/12 skipped (Art. 220 CPC; TJSP recess); Fri 18/12
    // (6), 17 (7), 16 (8), 15 (9), Mon 14/12/2026 (10). Gemini's example (in the City of São Paulo, which skips 25/01)
    // gives Fri 11/12/2026; tests/deadline_engine_round2.rs covers that variant.
    let deadline = only_deadline(w.case_a.id).await;
    assert_eq!(deadline.fatal_deadline, date(2026, 12, 14));
    let warnings = deadline.calculation.expect("calculation")["warnings"].to_string();
    assert!(warnings.contains("backward_deadline"));

    Ok(())
}

#[laravel::test]
async fn a_preset_must_match_the_hearing_type_and_the_hearing_must_stand(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let instruction = hearing(w.firm_a.id, w.case_a.id, "instruction", "2027-03-18T17:00:00Z").await;

    app.post(format!("/erp/juridico/audiencias/{}/prazos", instruction.id))
        .acting_as(&w.admin)
        .form(preset_form("art_334_5", "Réu"))
        .await
        .assert_invalid_messages(&[("rule", "não se aplica a este tipo de audiência")]);
    app.post(format!("/erp/juridico/audiencias/{}/prazos", instruction.id))
        .acting_as(&w.admin)
        .form(preset_form("art_999", "Qualquer"))
        .await
        .assert_invalid(&["rule"]);

    let mut cancelled = hearing(w.firm_a.id, w.case_a.id, "instruction", "2027-03-25T17:00:00Z").await;
    update!(cancelled { status: "cancelled" }).await?;
    app.post(format!("/erp/juridico/audiencias/{}/prazos", cancelled.id))
        .acting_as(&w.admin)
        .form(preset_form("art_455_1", "Testemunha"))
        .await
        .assert_invalid_messages(&[("rule", "cancelada")]);

    assert_eq!(
        Deadline::query()
            .filter(Deadline::legal_case_id.eq(w.case_a.id))
            .count()
            .await?,
        0
    );
    Ok(())
}

#[laravel::test]
async fn hearing_presets_need_permission_and_stay_in_the_firm(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let own = hearing(w.firm_a.id, w.case_a.id, "instruction", "2027-03-18T17:00:00Z").await;
    let foreign = hearing(w.case_b.firm_id, w.case_b.id, "instruction", "2027-03-18T17:00:00Z").await;

    app.post(format!("/erp/juridico/audiencias/{}/prazos", own.id))
        .acting_as(&w.collaborator)
        .form(preset_form("art_455_1", "Testemunha"))
        .await
        .assert_forbidden();
    app.post(format!("/erp/juridico/audiencias/{}/prazos", foreign.id))
        .acting_as(&w.admin)
        .form(preset_form("art_455_1", "Testemunha"))
        .await
        .assert_not_found();
    app.post(format!("/erp/juridico/audiencias/{}/prazos", own.id))
        .acting_as(&w.admin_b)
        .form(preset_form("art_455_1", "Testemunha"))
        .await
        .assert_not_found();
    app.post(format!("/erp/juridico/audiencias/{}/prazos", own.id))
        .form(preset_form("art_455_1", "Testemunha"))
        .await
        .assert_redirect();

    assert_eq!(
        Deadline::query()
            .filter(Deadline::legal_case_id.eq(w.case_a.id))
            .count()
            .await?,
        0
    );
    assert_eq!(
        Deadline::query()
            .filter(Deadline::legal_case_id.eq(w.case_b.id))
            .count()
            .await?,
        0
    );
    Ok(())
}

#[laravel::test]
async fn a_sealed_cases_hearing_is_not_found_for_non_members(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let mut sealed = create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        title: "Guarda do menor Joaquim",
        case_number: Some("0009999-11.2026.8.26.0100".to_string()),
    })
    .await?;
    sealed.seal(w.admin.id).await?;
    let instruction = hearing(w.firm_a.id, sealed.id, "instruction", "2027-03-18T17:00:00Z").await;

    // The autonomous lawyer may manage hearings but is not on the allow-list.
    app.post(format!("/erp/juridico/audiencias/{}/prazos", instruction.id))
        .acting_as(&w.autonomous)
        .form(preset_form("art_455_1", "Testemunha"))
        .await
        .assert_not_found();
    assert_eq!(
        Deadline::query()
            .filter(Deadline::legal_case_id.eq(sealed.id))
            .count()
            .await?,
        0
    );

    // A member creates it; the log carries ids and the citation, never the case text.
    app.post(format!("/erp/juridico/audiencias/{}/prazos", instruction.id))
        .acting_as(&w.admin)
        .form(preset_form("art_455_1", "Juntar AR da testemunha"))
        .await
        .assert_redirect();
    // Art. 455 §1º, 3 business days before Thu 18/03/2027: Wed 17 (1), Tue 16 (2), Mon 15/03/2027 (3).
    assert_eq!(only_deadline(sealed.id).await.fatal_deadline, date(2027, 3, 15));
    let logs = ActivityLog::query()
        .filter(ActivityLog::action.eq("hearing.deadline_created"))
        .get()
        .await?;
    assert_eq!(logs.len(), 1);
    assert!(!logs[0].metadata.to_string().contains("Joaquim"));

    Ok(())
}
