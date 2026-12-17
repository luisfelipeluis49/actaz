use std::io::Read as _;

use app::models::{Firm, FirmUser, Profile, User};
use flate2::read::DeflateDecoder;
use laravel::model::create;

mod erasure;
mod exports;
mod intake;
mod pseudonymization;

struct LgpdFixture {
    firm_a: Firm,
    admin_a: User,
    admin_a2: User,
    collaborator: User,
    admin_b: User,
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

    let admin_a2 = create!(User::factory() {
        name: "Segunda Administradora",
        email: "admin2@gammarogoncalves.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_a.id,
        user_id: admin_a2.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let firm_b = create!(Firm::factory() {
        name: "Escritório B",
        slug: "escritorio-b",
    })
    .await?;
    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin@escritoriob.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    Ok(LgpdFixture {
        firm_a,
        admin_a,
        admin_a2,
        collaborator,
        admin_b,
    })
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
