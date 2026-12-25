//! Keeps on a case the answer to "where does this case run?" (#519). Each write locks the case and reads it again: an
//! appeal saved at the same moment takes the case out of its comarca, and the answer with it.

use laravel::db;
use laravel::model::update;
use serde_json::json;

use crate::models::case_court::{answered_place, place_facts, place_of, runs_in_the_comarca};
use crate::models::deadline_workflow::invalid;
use crate::models::{LegalCase, record_activity};
use crate::services::crm_funnel::hold_firm;
use crate::support::deadlines::CourtRef;

const ON_APPEAL: &str = "Pelo cadastro, o processo não está na primeira instância: os feriados municipais não entram \
                         no cálculo dos prazos.";

/// The answer from the case page. An empty one is taken away: the comarca written on the case decides again.
pub async fn answer(seen: &LegalCase, code: Option<&str>, user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        hold_firm(tx, seen.firm_id).await?;
        LegalCase::lock(seen.firm_id, seen.id).await?;
        let mut legal_case = LegalCase::find_visible(user_id, seen.firm_id, seen.id).await?;
        let given = code.is_some_and(|code| !code.trim().is_empty());
        if given && !runs_in_the_comarca(&legal_case) {
            return Err(invalid("case_place", ON_APPEAL));
        }
        let place = answered_place(&legal_case, code).await?;
        store(&mut legal_case, place.and_then(|place| place.code()), user_id).await
    })
    .await
}

/// Keeps the answer given with a deadline, so nobody is asked again. The deadline is saved already, so an answer that no
/// longer fits is left out without a word: the case moved, or somebody else answered.
pub async fn remember_place(seen: &LegalCase, place: &CourtRef, user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        hold_firm(tx, seen.firm_id).await?;
        let mut legal_case = LegalCase::lock(seen.firm_id, seen.id).await?;
        let now = place_of(&legal_case).await?;
        let moved = place_facts(seen) != place_facts(&legal_case);
        if moved || !now.asks_place || !now.court.same_tribunal(place) {
            return Ok(());
        }
        store(&mut legal_case, place.code(), user_id).await
    })
    .await
}

async fn store(legal_case: &mut LegalCase, code: Option<String>, user_id: i64) -> laravel::Result<()> {
    if legal_case.calendar_ref == code {
        return Ok(());
    }
    update!(legal_case {
        calendar_ref: code.clone()
    })
    .await?;
    record_activity(
        Some(legal_case.firm_id),
        Some(user_id),
        "legal_case.calendar_chosen",
        Some("LegalCase"),
        Some(legal_case.id),
        json!({ "calendar_ref": code }),
    )
    .await?;
    Ok(())
}
