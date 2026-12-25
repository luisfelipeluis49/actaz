//! The first steps of a new firm (#519): a short list for its administrators, so an empty start page says where to
//! begin. A step is done when the data says so; nothing is ticked by hand.

use laravel::db;
use serde::Serialize;

use super::Viewer;
use crate::models::LegalCase;

#[derive(db::FromRow)]
struct Facts {
    team: bool,
    oab: bool,
    client: bool,
    rates: bool,
    two_factor: bool,
}

#[derive(Serialize)]
pub struct Step {
    /// The page has the words and the link of each key.
    key: &'static str,
    done: bool,
}

/// `None` for anyone but an administrator, after "Ocultar", and when every step is done.
pub(super) async fn load(viewer: &Viewer<'_>) -> laravel::Result<Option<Vec<Step>>> {
    let (firm_id, member_id) = (viewer.firm_id, viewer.member.id);
    let facts = db::query!(
        "SELECT
            (SELECT count(*) FROM firm_user WHERE firm_id = member.firm_id AND removed_at IS NULL) > 1 AS team,
            EXISTS (SELECT 1 FROM member_oab_registrations WHERE firm_id = member.firm_id AND active) AS oab,
            EXISTS (SELECT 1 FROM contacts WHERE firm_id = member.firm_id) AS client,
            EXISTS (SELECT 1 FROM firm_user
                    WHERE firm_id = member.firm_id AND default_hourly_rate_cents IS NOT NULL) AS rates,
            EXISTS (SELECT 1 FROM user_two_factor
                    WHERE user_id = member.user_id AND enabled_at IS NOT NULL) AS two_factor
        FROM firm_user AS member
        JOIN profiles ON profiles.id = member.profile_id
        WHERE member.firm_id = {firm_id} AND member.id = {member_id}
          AND profiles.name = 'Administrator' AND member.first_steps_hidden_at IS NULL"
    )
    .select_as::<Facts>()
    .await?
    .into_iter()
    .next();
    let Some(facts) = facts else {
        return Ok(None);
    };
    // Only a case this person may see: a ticked step must not tell that a sealed one exists.
    let has_case = LegalCase::query()
        .filter(LegalCase::visible_to(viewer.user.id, firm_id))
        .exists()
        .await?;
    Ok(open_steps(facts, has_case))
}

fn open_steps(facts: Facts, has_case: bool) -> Option<Vec<Step>> {
    let steps = [
        ("team", facts.team),
        ("oab", facts.oab),
        ("client", facts.client),
        ("case", has_case),
        ("rates", facts.rates),
        ("two_factor", facts.two_factor),
    ];
    let open = steps.iter().any(|(_, done)| !done);
    open.then(|| steps.map(|(key, done)| Step { key, done }).into())
}
