use std::io::Read as _;

use app::jobs::DeliverMailOutbox;
use app::mail::OutboxPlainMail;
use app::models::{Contact, Firm, FirmUser, Profile, User};
use app::services::portal;
use flate2::read::DeflateDecoder;
use laravel::mail;
use laravel::model::create;
use laravel::testing::{TestResponse, prelude::*};

mod correction;
mod erasure;
mod export_copy;
mod export_records;
mod exports;
mod intake;
mod interim_answers;
mod pseudonymization;
mod ready_answers;
mod unreadable;

struct LgpdFixture {
    firm_a: Firm,
    admin_a: User,
    admin_a2: User,
    collaborator: User,
    admin_b: User,
}

async fn add_active_member(
    firm: &Firm,
    profile: &Profile,
    name: &'static str,
    email: &'static str,
) -> laravel::Result<User> {
    let user = create!(User::factory() {
        name: name,
        email: email,
    })
    .await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id: profile.id,
        active: true,
    })
    .await?;
    Ok(user)
}

async fn escritorio_b_admin(profile: &Profile) -> laravel::Result<User> {
    let firm_b = create!(Firm::factory() {
        name: "Escritório B",
        slug: "escritorio-b",
    })
    .await?;
    add_active_member(&firm_b, profile, "Admin B", "admin@escritoriob.com.br").await
}

async fn setup_fixture() -> laravel::Result<LgpdFixture> {
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded collaborator");

    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");

    let admin_a2 = add_active_member(
        &firm_a,
        &admin_profile,
        "Segunda Administradora",
        "admin2@gammarogoncalves.com.br",
    )
    .await?;
    let admin_b = escritorio_b_admin(&admin_profile).await?;

    Ok(LgpdFixture {
        firm_a,
        admin_a,
        admin_a2,
        collaborator,
        admin_b,
    })
}

async fn portal_login(
    app: &Application,
    f: &LgpdFixture,
    contact: &Contact,
    email: &str,
) -> laravel::Result<TestResponse> {
    let mail = mail::fake();
    let invitation = portal::Invitation {
        actor_user_id: f.admin_a.id,
        ip: None,
        user_agent: None,
        portal_origin: "https://actaz.test",
    };
    portal::invite_contact(&f.firm_a, contact, email, invitation).await?;
    app.post("/portal/entrar")
        .form([("email", email)])
        .await
        .assert_redirect_to("/portal/codigo");
    DeliverMailOutbox::default().handle().await?;
    let sent = mail.sent::<OutboxPlainMail>();
    let magic_token = sent
        .last()
        .expect("login mail")
        .mailable()
        .body
        .lines()
        .find_map(|line| line.strip_prefix("Link de acesso: "))
        .and_then(|url| url.split("token=").nth(1))
        .expect("token")
        .trim()
        .to_string();
    let login_res = app.post("/portal/magic").form([("token", magic_token.as_str())]).await;
    login_res.assert_redirect_to("/portal");
    Ok(login_res)
}

fn find_zip_entry(zip_bytes: &[u8], filename: &str) -> Option<String> {
    let needle = filename.as_bytes();
    let mut pos = 0;
    while pos + 30 <= zip_bytes.len() {
        if &zip_bytes[pos..pos + 4] != b"PK\x03\x04" {
            break;
        }
        let comp_size = u32::from_le_bytes(zip_bytes[pos + 18..pos + 22].try_into().ok()?) as usize;
        let name_len = u16::from_le_bytes(zip_bytes[pos + 26..pos + 28].try_into().ok()?) as usize;
        let extra_len = u16::from_le_bytes(zip_bytes[pos + 28..pos + 30].try_into().ok()?) as usize;
        let name_start = pos + 30;
        let data_start = name_start + name_len + extra_len;
        let data_end = data_start + comp_size;
        if data_end > zip_bytes.len() {
            break;
        }
        if &zip_bytes[name_start..name_start + name_len] == needle {
            let mut decoder = DeflateDecoder::new(&zip_bytes[data_start..data_end]);
            let mut out = String::new();
            decoder.read_to_string(&mut out).ok()?;
            return Some(out);
        }
        pos = data_end;
    }
    None
}
