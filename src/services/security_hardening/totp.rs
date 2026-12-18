use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const RECOVERY_CHARSET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

pub fn generate_totp_secret() -> String {
    let mut bytes = [0u8; 20];
    fill_random_bytes(&mut bytes);
    base32_encode(&bytes)
}

pub fn totp_uri(email: &str, secret_b32: &str) -> String {
    let label = url_encode(email);
    format!("otpauth://totp/ActaZ:{label}?secret={secret_b32}&issuer=ActaZ&algorithm=SHA1&digits=6&period=30")
}

pub fn generate_recovery_codes() -> (Vec<String>, Vec<String>) {
    let mut codes = Vec::with_capacity(8);
    let mut hashes = Vec::with_capacity(8);
    let mut buf = [0u8; 8];
    for _ in 0..8 {
        fill_random_bytes(&mut buf);
        let mut raw = String::with_capacity(9);
        for (i, b) in buf.iter().enumerate() {
            if i == 4 {
                raw.push('-');
            }
            raw.push(RECOVERY_CHARSET[(*b as usize) % RECOVERY_CHARSET.len()] as char);
        }
        hashes.push(hash_recovery_code(&raw));
        codes.push(raw);
    }
    (codes, hashes)
}

pub fn hash_recovery_code(code: &str) -> String {
    let normalized: String = code
        .trim()
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let digest = Sha256::digest(normalized.as_bytes());
    hex::encode(digest)
}

pub fn compute_totp_code(secret_b32: &str, step: u64) -> Option<String> {
    let key = base32_decode(secret_b32)?;
    let mut mac = <Hmac<Sha1> as KeyInit>::new_from_slice(&key).ok()?;
    mac.update(&step.to_be_bytes());
    let hash = mac.finalize().into_bytes();
    let offset = (hash[19] & 0x0f) as usize;
    let binary = ((u32::from(hash[offset]) & 0x7f) << 24)
        | (u32::from(hash[offset + 1]) << 16)
        | (u32::from(hash[offset + 2]) << 8)
        | u32::from(hash[offset + 3]);
    let otp = binary % 1_000_000;
    Some(format!("{otp:06}"))
}

pub fn verify_totp_code(secret_b32: &str, code: &str, now_secs: i64, last_used_step: Option<i64>) -> Option<i64> {
    let trimmed = code.trim();
    if trimmed.len() != 6 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let current_step = now_secs.div_euclid(30);
    for offset in [-1_i64, 0, 1] {
        let step = current_step + offset;
        if step < 0 {
            continue;
        }
        if last_used_step.is_some_and(|prev| step <= prev) {
            continue;
        }
        if let Some(expected) = compute_totp_code(secret_b32, step as u64)
            && bool::from(expected.as_bytes().ct_eq(trimmed.as_bytes()))
        {
            return Some(step);
        }
    }
    None
}

fn fill_random_bytes(dest: &mut [u8]) {
    for chunk in dest.chunks_mut(16) {
        let bytes = uuid::Uuid::new_v4().into_bytes();
        let len = chunk.len();
        chunk.copy_from_slice(&bytes[..len]);
    }
}

fn base32_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() * 8).div_ceil(5));
    let mut buffer = 0u32;
    let mut bits_left = 0u8;
    for &b in data {
        buffer = (buffer << 8) | u32::from(b);
        bits_left += 8;
        while bits_left >= 5 {
            bits_left -= 5;
            let idx = ((buffer >> bits_left) & 0x1f) as usize;
            out.push(BASE32_ALPHABET[idx] as char);
        }
    }
    if bits_left > 0 {
        let idx = ((buffer << (5 - bits_left)) & 0x1f) as usize;
        out.push(BASE32_ALPHABET[idx] as char);
    }
    out
}

fn base32_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buffer = 0u32;
    let mut bits_left = 0u8;
    for ch in input.trim().bytes() {
        if ch == b'=' || ch == b' ' || ch == b'-' {
            continue;
        }
        let upper = ch.to_ascii_uppercase();
        let val = BASE32_ALPHABET.iter().position(|&c| c == upper)? as u32;
        buffer = (buffer << 5) | val;
        bits_left += 5;
        if bits_left >= 8 {
            bits_left -= 8;
            out.push(((buffer >> bits_left) & 0xff) as u8);
        }
    }
    Some(out)
}

fn url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
