//! Erasure: removing a member with pseudonymization, data subjects' erasure requests, and lifting the secrecy of a
//! sealed case (#105, #81 round 2 F5 item 7, F6 and I11; ADR 0019).
//!
//! Lei 13.709/2018 (LGPD) Art. 13 §4º: "a pseudonimização é o tratamento por meio do qual um dado perde a
//! possibilidade de associação, direta ou indireta, a um indivíduo, senão pelo uso de informação adicional mantida
//! separadamente pelo controlador em ambiente controlado e seguro." Art. 7º VI: processing "para o exercício regular
//! de direitos em processo judicial, administrativo ou arbitral". Art. 18 VI: "eliminação dos dados pessoais tratados
//! com o consentimento do titular, exceto nas hipóteses previstas no art. 16 desta Lei".

use app::models::court_credential::CourtCredential;
use app::models::{ActivityLog, Firm, FirmUser, LegalCase, Profile, User};
use app::services::retention;
use laravel::model::create;
use laravel::time::{ToSpan, civil};

mod lifting;
mod removal;
mod requests;

const TITLE: &str = "Inventário da família Andrade";
const DECISION: &str = "Decisão de fls. 212 que revogou o segredo de justiça";

struct Fixture {
    firm_a: Firm,
    admin_a: User,
    /// Autonomous lawyer: `law.cases.manage`, not `law.cases.sealed.manage`, not on the allow-list.
    outsider: User,
    /// Supervised lawyer, the member removed in the removal tests.
    member: User,
    member_membership: FirmUser,
    admin_b: User,
    sealed: LegalCase,
}

async fn fixture() -> laravel::Result<Fixture> {
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = user_by_email("admin@gammarogoncalves.com.br").await?;
    let outsider = user_by_email("autonomo@gammarogoncalves.com.br").await?;
    let member = user_by_email("supervisionado@gammarogoncalves.com.br").await?;
    let member_membership = FirmUser::active_in_firm(member.id, firm_a.id)
        .await?
        .expect("membership");

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_b = create!(User::factory() { email: "admin-b@outro.com.br" }).await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: profile("Administrator").await?.id,
        active: true,
    })
    .await?;

    let mut sealed = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: TITLE,
    })
    .await?;
    sealed.seal(admin_a.id).await?;

    Ok(Fixture {
        firm_a,
        admin_a,
        outsider,
        member,
        member_membership,
        admin_b,
        sealed,
    })
}

async fn user_by_email(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

async fn profile(name: &str) -> laravel::Result<Profile> {
    Ok(Profile::query()
        .filter(Profile::name.eq(name))
        .first()
        .await?
        .expect("seeded profile"))
}

async fn credential(firm_id: i64, holder: Option<i64>, portal: &str) -> laravel::Result<CourtCredential> {
    create!(CourtCredential {
        firm_id: firm_id,
        portal_name: portal,
        login: "login-secreto".to_string(),
        password: "senha-secreta".to_string(),
        holder_user_id: holder,
    })
    .await
}

fn years_ago(years: i64) -> civil::Date {
    retention::today()
        .expect("today")
        .checked_sub(years.years())
        .expect("date")
}

async fn logs(action: &str) -> laravel::Result<Vec<ActivityLog>> {
    ActivityLog::query()
        .filter(ActivityLog::action.eq(action))
        .order_by(ActivityLog::id.asc())
        .get()
        .await
}

// --- Removing a member -------------------------------------------------------------------------------------------
