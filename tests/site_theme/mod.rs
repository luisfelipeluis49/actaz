use std::io::Cursor;

use app::models::{Firm, FirmUser, Profile, User};
use image::{ImageBuffer, ImageFormat, Rgba};
use laravel::model::create;

mod access;
mod logo_upload;
mod validation;

const SETTINGS: &str = "/adm/site-identity";
const SECOND_HOST: &str = "tema-segundo.example.test";

async fn demo_firm() -> laravel::Result<Firm> {
    Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await
}

async fn demo_admin() -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await
}

async fn non_admin_lawyer() -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first_or_fail()
        .await
}

async fn second_firm_with_admin() -> laravel::Result<(Firm, User)> {
    let firm = create!(Firm::factory() {
        name: "Segundo Escritório",
        domain: Some(SECOND_HOST.to_owned()),
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    let user = create!(User::factory() {
        email: "admin-segundo@example.test",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;
    Ok((firm, user))
}

fn valid_png_bytes(width: u32, height: u32) -> Vec<u8> {
    let img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_pixel(width, height, Rgba([30, 46, 69, 255]));
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png).unwrap();
    out
}

/// Inserts a PNG `tEXt` chunk before `IEND` to simulate embedded metadata that must be stripped.
fn png_with_metadata(width: u32, height: u32, secret_text: &str) -> Vec<u8> {
    let base = valid_png_bytes(width, height);
    let iend_offset = base.len() - 12;
    let mut payload = b"GPSInfo\0".to_vec();
    payload.extend_from_slice(secret_text.as_bytes());
    let len = (payload.len() as u32).to_be_bytes();
    let mut chunk = Vec::new();
    chunk.extend_from_slice(&len);
    chunk.extend_from_slice(b"tEXt");
    chunk.extend_from_slice(&payload);
    let crc = crc32(b"tEXt", &payload);
    chunk.extend_from_slice(&crc.to_be_bytes());

    let mut out = Vec::with_capacity(base.len() + chunk.len());
    out.extend_from_slice(&base[..iend_offset]);
    out.extend_from_slice(&chunk);
    out.extend_from_slice(&base[iend_offset..]);
    out
}

fn crc32(kind: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in kind.iter().chain(data.iter()) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}
