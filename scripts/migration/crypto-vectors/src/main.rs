//! Crypto parity vectors for the Go port (issue #258, F4b). TEST-ONLY keys; never put a real key here.
//!
//! `crypto-vectors gen`            prints Rust-written ciphertexts as JSON (the committed fixture).
//! `crypto-vectors verify <file>`  decrypts a Go-written fixture with the Rust code and exits non-zero on a mismatch.
//!
//! INTENTIONALLY PINNED: `laravel-rust-core =0.3.0` and the crates in Cargo.lock are the versions of `rust-final`, so the
//! oracle cannot drift from what production wrote. Do not bump them.
//!
//! The vault and blind-index functions are frozen oracle copies (see oracle.rs) of `src/services/vault.rs` and
//! `src/support/blind_index.rs` at tag `rust-final`; only the random nonce is passed in so the output is reproducible. Column encryption is the framework's
//! `laravel::crypt::Encrypter` (laravel-rust-core 0.3.0), unchanged.

mod oracle;

use laravel::crypt::{Cipher, Encrypter};
use serde_json::{Value, json};

use oracle::{associated_data, decrypt_envelope, derive_app_key, encode, encrypt_envelope, firm_index, unwrap};

/// Test-only application keys (32 bytes, base64). Not secrets.
const CURRENT: &str = "base64:VEVTVC1PTkxZLWN1cnJlbnQta2V5LTAxMjM0NTY3ODk=";
const PREVIOUS: &str = "base64:VEVTVC1PTkxZLXByZXZpb3VzLWtleS0wMTIzNDU2Nzg=";
const CASE_TEXT: &str = r#"{"title":"Processo de teste","case_number":"0000001-02.2026.8.26.0100","subject":"ação ç ã é","opposing_party":null,"description":"line1\nline2 \"quoted\""}"#;
const LABELS: [&str; 5] = [
    "actaz.legal-cases.cnj-index.v1",
    "actaz.process-movements.raw-hash.v1",
    "actaz.crm.conflict-document.v1",
    "actaz.crm.conflict-hit.v1",
    "actaz.crm.conflict-snapshot.v1",
];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("gen") => println!("{}", serde_json::to_string_pretty(&generate()).expect("serializes")),
        Some("verify") => verify(args.get(2).expect("usage: crypto-vectors verify <file>")),
        _ => panic!("usage: crypto-vectors gen | verify <file>"),
    }
}

fn encrypter(key: &str, cipher: Cipher) -> Encrypter {
    Encrypter::new(key, cipher).expect("test key")
}

fn generate() -> Value {
    let mut columns = Vec::new();
    for cipher in [Cipher::Aes256Cbc, Cipher::Aes256Gcm] {
        for (which, key) in [("current", CURRENT), ("previous", PREVIOUS)] {
            let e = encrypter(key, cipher);
            for (kind, plain) in [("string", "segredo ç ã é 123"), ("json", CASE_TEXT), ("string", "")] {
                // `Encrypted<String>` encrypts the raw text, and `Encrypted<CaseText>` the JSON text the app encodes first.
                let payload = e.encrypt_string(plain).expect("encrypts");
                columns.push(json!({"cipher": cipher.to_string(), "key": which, "kind": kind, "plaintext": plain, "payload": payload}));
            }
            // `encrypt::<T>` (serde JSON) is what a non-string Encrypted<T> field uses.
            let value = json!({"login": "u", "password": "p\"ç", "notes": null});
            let payload = e.encrypt(&value).expect("encrypts");
            columns.push(json!({"cipher": cipher.to_string(), "key": which, "kind": "serde", "plaintext": value.to_string(), "payload": payload}));
        }
    }
    json!({
        "_note": "TEST-ONLY keys. Rust-written vectors; regenerate with `cargo run --offline -- gen`.",
        "keys": {"current": CURRENT, "previous": PREVIOUS},
        "columns": columns,
        "vault": vault_vectors(),
        "blind_indexes": blind_vectors(),
        "legacy_sha256": legacy_vectors(),
    })
}

fn raw_key(key: &str) -> Vec<u8> {
    encrypter(key, Cipher::Aes256Gcm).key().to_vec()
}

fn vault_vectors() -> Value {
    let mut envelopes = Vec::new();
    let data_key = [7u8; 32];
    for (n, purpose) in ["title", "content", "wrapped-key"].into_iter().enumerate() {
        let (firm, id) = (42i64, 9001i64);
        let aad = associated_data(firm, id, purpose.as_bytes());
        let nonce = [n as u8 + 1; 12];
        let plain = format!("vault {purpose} ç").into_bytes();
        let envelope = encrypt_envelope(&data_key, &nonce, &aad, &plain);
        envelopes.push(json!({
            "purpose": purpose, "firm_id": firm, "id": id, "data_key_hex": hex::encode(data_key),
            "aad_hex": hex::encode(&aad), "plaintext_hex": hex::encode(&plain),
            "envelope_hex": hex::encode(&envelope), "db": encode(&envelope),
        }));
    }
    let mut wrapped = Vec::new();
    for (which, key) in [("current", CURRENT), ("previous", PREVIOUS)] {
        let wrap_key = derive_app_key(&raw_key(key));
        let aad = associated_data(42, 9001, b"wrapped-key");
        let envelope = encrypt_envelope(&wrap_key, &[9u8; 12], &aad, &data_key);
        wrapped.push(json!({"key": which, "firm_id": 42, "id": 9001, "data_key_hex": hex::encode(data_key), "wrapped": encode(&envelope)}));
    }
    json!({"envelopes": envelopes, "wrapped_keys": wrapped})
}

fn blind_vectors() -> Value {
    let key = raw_key(CURRENT);
    let mut out = Vec::new();
    for label in LABELS {
        for (firm, value) in [
            (1i64, "0000001-02.2026.8.26.0100"),
            (2, "0000001-02.2026.8.26.0100"),
            (1, "12345678901"),
        ] {
            out.push(json!({"label": label, "firm_id": firm, "value": value, "index": firm_index(&key, label.as_bytes(), firm, value)}));
        }
    }
    json!(out)
}

fn legacy_vectors() -> Value {
    use sha2::{Digest, Sha256};
    // `phone_hash_for_firm` (webhook.rs): sha256("{firm}:{phone}"), unkeyed until #228; `text_hash` (contact_intake.rs).
    let phone = |firm: i64, p: &str| {
        let mut h = Sha256::new();
        h.update(firm.to_string().as_bytes());
        h.update(b":");
        h.update(p.as_bytes());
        hex::encode(h.finalize())
    };
    json!({
        "phone_hash": [{"firm_id": 1, "phone": "5511999998888", "hash": phone(1, "5511999998888")}],
        "text_hash": [{"text": "Consinto com o tratamento", "hash": hex::encode(Sha256::digest("Consinto com o tratamento".as_bytes()))}],
    })
}

fn verify(path: &str) {
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("reads")).expect("parses");
    let mut checked = 0;
    for c in doc["columns"].as_array().expect("columns") {
        let cipher: Cipher = c["cipher"].as_str().expect("cipher").parse().expect("cipher name");
        let key = if c["key"] == "previous" { PREVIOUS } else { CURRENT };
        // A rotated row is decrypted by an encrypter holding the current key, then the previous one.
        let plain = encrypter(key, cipher)
            .decrypt_string(c["payload"].as_str().expect("payload"))
            .expect("Rust decrypts the Go column");
        assert_eq!(plain, c["plaintext"].as_str().expect("plaintext"), "column plaintext");
        checked += 1;
    }
    for e in doc["vault"]["envelopes"].as_array().expect("envelopes") {
        let data_key: [u8; 32] = hex::decode(e["data_key_hex"].as_str().expect("k"))
            .expect("hex")
            .try_into()
            .expect("32");
        let aad = hex::decode(e["aad_hex"].as_str().expect("aad")).expect("hex");
        let envelope = hex::decode(e["envelope_hex"].as_str().expect("env")).expect("hex");
        let plain = decrypt_envelope(&data_key, &aad, &envelope).expect("Rust opens the Go envelope");
        assert_eq!(
            hex::encode(plain),
            e["plaintext_hex"].as_str().expect("p"),
            "envelope plaintext"
        );
        checked += 1;
    }
    for w in doc["vault"]["wrapped_keys"].as_array().expect("wrapped") {
        let key = if w["key"] == "previous" { PREVIOUS } else { CURRENT };
        let wrapped = unwrap(
            &derive_app_key(&raw_key(key)),
            w["firm_id"].as_i64().expect("f"),
            w["id"].as_i64().expect("i"),
            w["wrapped"].as_str().expect("w"),
        );
        assert_eq!(
            hex::encode(wrapped.expect("Rust unwraps the Go key")),
            w["data_key_hex"].as_str().expect("d"),
            "wrapped key"
        );
        checked += 1;
    }
    let key = raw_key(CURRENT);
    for b in doc["blind_indexes"].as_array().expect("blind") {
        let index = firm_index(
            &key,
            b["label"].as_str().expect("l").as_bytes(),
            b["firm_id"].as_i64().expect("f"),
            b["value"].as_str().expect("v"),
        );
        assert_eq!(index, b["index"].as_str().expect("i"), "blind index");
        checked += 1;
    }
    println!("OK: Rust verified {checked} Go-written vectors");
}
