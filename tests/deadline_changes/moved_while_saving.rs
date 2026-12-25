//! A publication that goes to another case while a deadline is being made from it (#519). The two writes meet on the
//! publication's row. The deadline left behind is marked like any other, and nothing says where the publication went.

use app::models::{Deadline, LegalCase, Publication, PublicationDeadline, User};
use laravel::db::{self, query};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::civil::date;

use super::support::*;
use crate::common::members::member_with_permissions;
use crate::common::second_connection::{commit, own_pid, second, until_it_waits};

const OTHER_TITLE: &str = "Inventário Reservado Zulmira";
const OTHER_NUMBER: &str = "0009999-12.2026.8.26.0100";

/// Case A with its linked publication, and the case it is about to go to.
async fn linked(w: &World) -> laravel::Result<(LegalCase, Publication)> {
    let other = create!(LegalCase::factory() {
        firm_id: w.firm.id,
        title: OTHER_TITLE,
        case_number: Some(OTHER_NUMBER.to_string()),
    })
    .await?;
    let publication = create!(Publication::factory() {
        firm_id: w.firm.id,
        legal_case_id: Some(w.case.id),
        availability_date: date(2026, 9, 4),
        status: "matched",
    })
    .await?;
    Ok((other, publication))
}

async fn save(app: &Application, publication: &Publication, actor: &User, assignee: i64) -> TestResponse {
    let form = [
        ("title", "Contestação".to_string()),
        ("kind", "procedural".to_string()),
        ("length", "15".to_string()),
        ("unit", "business_days".to_string()),
        ("soft_offset_days", "2".to_string()),
        ("assignee_id", assignee.to_string()),
    ];
    app.post(format!("/erp/juridico/publicacoes/{}/prazos", publication.id))
        .acting_as(actor)
        .form(form.to_vec())
        .await
}

/// Saves the form while another connection has moved the publication and not yet committed. The request reads the
/// publication on its former case, and then waits for its row.
async fn save_while_it_moves(
    app: &Application,
    w: &World,
    publication: &Publication,
    actor: &User,
    to: &LegalCase,
) -> laravel::Result<(TestResponse, Deadline)> {
    let pid = own_pid().await?;
    commit(db::default_connection()?).await?;
    second()?
        .query("UPDATE publications SET legal_case_id = $1 WHERE id = $2")
        .bind(to.id)
        .bind(publication.id)
        .update()
        .await?;
    let the_move = async {
        until_it_waits(pid).await?;
        commit(second()?).await
    };
    let (answer, the_move) = tokio::join!(save(app, publication, actor, w.lawyer.id), the_move);
    the_move?;
    let deadline = Deadline::query()
        .filter(Deadline::legal_case_id.eq(w.case.id))
        .order_by(Deadline::id.desc())
        .first()
        .await?
        .expect("the deadline");
    Ok((answer, deadline))
}

async fn marked(deadline: &Deadline) -> laravel::Result<bool> {
    let link = PublicationDeadline::query()
        .filter(PublicationDeadline::deadline_id.eq(deadline.id))
        .first()
        .await?
        .expect("the link");
    Ok(link.moved_at.is_some())
}

#[laravel::test]
async fn a_deadline_saved_while_its_publication_moves_is_marked(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let (other, publication) = linked(&w).await?;

    let (answer, deadline) = save_while_it_moves(&app, &w, &publication, &w.admin, &other).await?;

    let page = format!("/erp/juridico/prazos/{}", deadline.id);
    answer
        .assert_redirect_to(page.clone())
        .assert_session_where("warning", |text: String| {
            text.contains("foi movida para outro processo")
        });
    assert!(marked(&deadline).await?);
    assert_eq!(Publication::find_or_fail(publication.id).await?.status, "matched");
    app.get(&page)
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("moved_publication.warns", true);
    let lawyer = w.lawyer.id;
    let told = query!("SELECT count(*) FROM in_app_notifications WHERE user_id = {lawyer} AND body LIKE '%movida%'")
        .scalar::<i64>()
        .await?;
    assert_eq!(told, Some(1));
    Ok(())
}

#[laravel::test]
async fn the_answer_does_not_name_a_case_its_reader_may_not_see(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let (other, publication) = linked(&w).await?;
    let mut sealed = LegalCase::find_or_fail(other.id).await?;
    sealed.seal(w.admin.id).await?;
    let permissions = [
        "law.cases.view",
        "law.cases.manage",
        "law.publications.view",
        "law.publications.manage",
    ];
    let outsider = member_with_permissions(&w.firm, &permissions).await?;

    let (answer, deadline) = save_while_it_moves(&app, &w, &publication, &outsider, &sealed).await?;

    let page = format!("/erp/juridico/prazos/{}", deadline.id);
    answer.assert_redirect_to(page.clone());
    assert!(marked(&deadline).await?);
    app.get(&page)
        .acting_as(&outsider)
        .await
        .assert_ok()
        .assert_dont_see(OTHER_TITLE)
        .assert_dont_see(OTHER_NUMBER)
        .assert_inertia()
        .equals("moved_publication.publication_href", serde_json::Value::Null);
    Ok(())
}
