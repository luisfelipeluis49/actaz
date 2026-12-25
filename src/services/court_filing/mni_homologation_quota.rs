//! How many test probes may leave in one day (#457).
//!
//! The count is the append-only certificate usage log itself: the row is written before the request
//! leaves, under a lock of the court, so two administrators can never share the last place.

use laravel::db;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_credential::{ACTION_HOMOLOGATION_TEST, OUTCOME_OK};
use crate::services::court_filing::credentials::append_usage_log_tx;

/// One firm, one court, one day in Brasília time.
pub const MAX_PROBES_PER_FIRM_COURT_DAY: i64 = 10;
/// All firms together on one court. The court sees one sender: this server.
pub const MAX_PROBES_PER_COURT_DAY: i64 = 50;

enum Quota {
    Free,
    FirmSpent,
    CourtSpent,
}

/// Takes one place of today for this court, or refuses with nothing sent.
pub(super) async fn reserve_homologation_probe(
    firm_id: i64,
    user_id: i64,
    credential_id: i64,
    court_code: &str,
) -> laravel::Result<()> {
    let quota = db::transaction(async move |tx| {
        tx.query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("mni-homologation-probe:{court_code}"))
            .statement()
            .await?;
        let quota = quota_today(tx, firm_id, court_code).await?;
        if matches!(quota, Quota::Free) {
            append_usage_log_tx(
                tx,
                firm_id,
                Some(credential_id),
                Some(user_id),
                None,
                ACTION_HOMOLOGATION_TEST,
                OUTCOME_OK,
                Some(court_code),
            )
            .await?;
        }
        Ok(quota)
    })
    .await?;
    quota.into_result()
}

impl Quota {
    fn into_result(self) -> laravel::Result<()> {
        match self {
            Quota::Free => Ok(()),
            Quota::FirmSpent => Err(invalid(
                "court_code",
                &format!(
                    "O escritório já fez {MAX_PROBES_PER_FIRM_COURT_DAY} testes neste tribunal hoje. Nada foi enviado. \
                 Tente novamente amanhã."
                ),
            )),
            Quota::CourtSpent => Err(invalid(
                "court_code",
                "O limite diário de testes deste tribunal foi atingido. Nada foi enviado. Tente novamente amanhã.",
            )),
        }
    }
}

async fn quota_today(tx: &mut db::Transaction<'_>, firm_id: i64, court_code: &str) -> laravel::Result<Quota> {
    let (of_firm, of_court) = tx
        .query(
            "SELECT COUNT(*) FILTER (WHERE firm_id = $1), COUNT(*)
             FROM certificate_usage_logs
             WHERE action = 'homologation_test' AND court_code = $2
               AND created_at >= date_trunc('day', NOW(), 'America/Sao_Paulo')",
        )
        .bind(firm_id)
        .bind(court_code)
        .select_as::<(i64, i64)>()
        .await?
        .first()
        .copied()
        .unwrap_or((0, 0));
    if of_firm >= MAX_PROBES_PER_FIRM_COURT_DAY {
        return Ok(Quota::FirmSpent);
    }
    if of_court >= MAX_PROBES_PER_COURT_DAY {
        return Ok(Quota::CourtSpent);
    }
    Ok(Quota::Free)
}
