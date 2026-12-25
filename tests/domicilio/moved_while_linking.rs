//! The publication goes to another case while the deadline of its act is being made from a communication (#519): the
//! deadline stays on the communication's case, its link is marked, and its responsible person is told.

use app::models::PublicationDeadline;
use laravel::db::{self, query};

use super::*;
use crate::common::second_connection::{commit, own_pid, second, until_it_waits};

/// The paired publication of an intimation that becomes tacit on 19/03, and the case the publication goes to.
async fn paired(app: &Application) -> laravel::Result<(World, Publication, LegalCase)> {
    let w = world(app).await?;
    let publication = create!(Publication::factory() {
        firm_id: w.firm_a.id,
        legal_case_id: Some(w.case_a.id),
        source: "djen",
        availability_date: date(2027, 3, 8),
    })
    .await?;
    let other = create!(LegalCase::factory() { firm_id: w.firm_a.id, title: "Outro processo" }).await?;
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)]);
    app.travel_to(instant("2027-03-19T15:00:00Z"));
    Ok((w, publication, other))
}

#[laravel::test]
async fn a_tacit_deadline_made_while_its_publication_moves_is_marked(app: Application) -> laravel::Result<()> {
    let (w, publication, other) = paired(&app).await?;
    let pid = own_pid().await?;
    commit(db::default_connection()?).await?;
    second()?
        .query("UPDATE publications SET legal_case_id = $1 WHERE id = $2")
        .bind(other.id)
        .bind(publication.id)
        .update()
        .await?;
    let the_move = async {
        until_it_waits(pid).await?;
        commit(second()?).await
    };

    let ((), the_move) = tokio::join!(sync(&w, date(2027, 3, 19)), the_move);

    the_move?;
    let made = deadlines(w.case_a.id).await;
    assert_eq!(made.len(), 1);
    assert_eq!(communication("C-1").await.deadline_id, Some(made[0].id));
    let link = PublicationDeadline::query()
        .filter(PublicationDeadline::deadline_id.eq(made[0].id))
        .first()
        .await?
        .expect("the link");
    assert!(link.moved_at.is_some());
    let responsible = w.autonomous.id;
    let told =
        query!("SELECT count(*) FROM in_app_notifications WHERE user_id = {responsible} AND body LIKE '%movida%'")
            .scalar::<i64>()
            .await?;
    assert_eq!(told, Some(1));
    Ok(())
}
