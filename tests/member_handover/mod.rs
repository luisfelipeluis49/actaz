//! The open work of a person who leaves the firm (#519, ADR 0019): counted, handed over, and never lost.

use app::models::{Deadline, Firm, FirmUser, LegalCase, Task, User};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use crate::common::members::{ADMIN_EMAIL, LAWYER_EMAIL, seeded_firm, seeded_user};

mod confidential;
mod every_kind;
mod handing_over;
mod hidden_work;
mod in_between;
mod left_behind;

struct World {
    firm: Firm,
    admin: User,
    lawyer: User,
    /// The member who leaves.
    leaver: User,
    membership: FirmUser,
    legal_case: LegalCase,
    deadline: Deadline,
}

/// The leaver has one case, one open deadline, and one open and one finished task in it.
async fn world() -> laravel::Result<World> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    let leaver = seeded_user("supervisionado@gammarogoncalves.com.br").await?;
    let membership = FirmUser::active_in_firm(leaver.id, firm.id).await?.expect("membership");
    let legal_case = case_of(&firm, &leaver).await?;
    let deadline = deadline_of(&legal_case, &leaver).await?;
    for status in ["todo", "done"] {
        create!(Task::factory() {
            firm_id: firm.id,
            legal_case_id: Some(legal_case.id),
            assignee_id: Some(leaver.id),
            status: status,
        })
        .await?;
    }
    Ok(World {
        firm,
        admin,
        lawyer,
        leaver,
        membership,
        legal_case,
        deadline,
    })
}

async fn case_of(firm: &Firm, responsible: &User) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm.id,
        responsible_user_id: Some(responsible.id),
    })
    .await
}

async fn deadline_of(legal_case: &LegalCase, assignee: &User) -> laravel::Result<Deadline> {
    create!(Deadline::factory() {
        firm_id: legal_case.firm_id,
        legal_case_id: legal_case.id,
        assignee_id: Some(assignee.id),
    })
    .await
}

impl World {
    async fn open_work(&self, app: &Application, viewer: &User) -> TestResponse {
        app.get(format!("/adm/users/{}/trabalho", self.membership.id))
            .acting_as(viewer)
            .await
    }

    async fn remove(&self, app: &Application, actor: &User, answers: &[(&str, String)]) -> TestResponse {
        app.delete(format!("/adm/users/{}", self.membership.id))
            .acting_as(actor)
            .form(answers.iter().map(|(kind, to)| (*kind, to.clone())).collect::<Vec<_>>())
            .await
    }

    /// Everything goes to one person.
    fn all_to(&self, user: &User) -> Vec<(&'static str, String)> {
        ["cases", "deadlines", "tasks"]
            .map(|kind| (kind, user.id.to_string()))
            .to_vec()
    }

    async fn still_a_member(&self) -> laravel::Result<bool> {
        Ok(FirmUser::find_or_fail(self.membership.id).await?.removed_at.is_none())
    }

    async fn deadline_now(&self) -> laravel::Result<Deadline> {
        Deadline::find_or_fail(self.deadline.id).await
    }
}
