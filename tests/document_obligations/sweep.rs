use super::{add, date, fixture, notifications, set_suspended, sweep_at};
use app::models::LegalCase;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

// --- Sweep ----------------------------------------------------------------------------------------------------------

#[laravel::test]
async fn the_sweep_sends_each_slot_once_and_a_retry_sends_nothing(_: Application) -> laravel::Result<()> {
    let fx = fixture().await?;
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
async fn a_claim_taken_by_another_worker_blocks_the_send(_: Application) -> laravel::Result<()> {
    let fx = fixture().await?;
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
async fn overdue_alerts_repeat_weekly_until_closed(_: Application) -> laravel::Result<()> {
    let fx = fixture().await?;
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
async fn notifications_never_carry_the_title_or_notes(_: Application) -> laravel::Result<()> {
    let fx = fixture().await?;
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
async fn a_suspended_responsible_member_hands_the_alert_to_the_admins(_: Application) -> laravel::Result<()> {
    let fx = fixture().await?;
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
async fn members_who_cannot_see_a_sigiloso_case_are_not_notified(_: Application) -> laravel::Result<()> {
    let fx = fixture().await?;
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
