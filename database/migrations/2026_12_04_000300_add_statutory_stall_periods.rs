use laravel::db::AnyTransaction;

/// Statutory stall periods (#106, #81 round 2 G3): the case fields the alerts read, and the alert kinds.
/// See `docs/domain/stagnation-alerts.md` §9. Every new column is nullable or has a default, so existing rows,
/// factories and parallel branches keep working.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("legal_cases", |table| {
            // `execution` (título extrajudicial), `sentence_enforcement` (cumprimento de sentença) or
            // `tax_enforcement` (execução fiscal, Lei 6.830/1980). NULL: not an enforcement case.
            table.string("enforcement_kind").length(30).nullable();
            // "Ciência da primeira tentativa infrutífera de localização do devedor ou de bens penhoráveis"
            // (CPC Art. 921 §4º; Lei 6.830/1980 Art. 40), as recorded by the lawyer.
            table.date("unsuccessful_attempt_known_on").nullable();
            // Substantive prescription period of the claim, in years, given by the lawyer (tax enforcement
            // defaults to 5 when NULL).
            table.integer("prescription_years").nullable();
            // Date since which an act or diligence is pending on the plaintiff client (CPC Art. 485 III).
            table.date("plaintiff_pending_since").nullable();
        })
        .await?;

    tx.schema()
        .alter("stagnation_alerts", |table| {
            // `threshold` (#31, the firm's own days) or one of the statutory kinds of #106.
            table.string("kind").length(30).default("threshold");
            // Which step of the kind fired (e.g. `300`/`365` days for Art. 485 II). NULL for `threshold`.
            table.string("stage").length(20).nullable();
            // The statutory date the alert points at (one year of stall, end of the suspension, prescription).
            table.date("legal_date").nullable();
        })
        .await?;

    // One open alert per case and kind (was: per case), so a statutory alert never hides the firm's own one.
    tx.query("DROP INDEX stagnation_alerts_one_open_per_case").statement().await?;
    tx.query(
        "CREATE UNIQUE INDEX stagnation_alerts_one_open_per_case_kind ON stagnation_alerts (legal_case_id, kind) \
         WHERE status = 'open'",
    )
    .statement()
    .await?;

    Ok(())
}
