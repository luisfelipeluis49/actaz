use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;

pub const SIGNATURE_REPLAY_WINDOW_SECS: i64 = 300;
pub const ROTATION_GRACE_HOURS: i64 = 24;

pub fn compute_signature(secret: &str, timestamp: i64, body: &str) -> String {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(secret.as_bytes()).expect("HMAC accepts keys of any size");
    mac.update(format!("{timestamp}.{body}").as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

pub fn build_signature_header(
    primary_secret: &str,
    previous_secret: Option<&str>,
    timestamp: i64,
    body: &str,
) -> String {
    let primary = compute_signature(primary_secret, timestamp, body);
    match previous_secret {
        Some(prev) if !prev.is_empty() => {
            let secondary = compute_signature(prev, timestamp, body);
            format!("t={timestamp},v1={primary},v1={secondary}")
        }
        _ => format!("t={timestamp},v1={primary}"),
    }
}

pub fn verify_signature(
    secret: &str,
    timestamp_header: &str,
    body: &str,
    signature_header: &str,
    now_secs: i64,
) -> bool {
    let Some((ts, signatures)) = parse_signature_header(signature_header) else {
        return false;
    };
    if timestamp_header.trim() != ts.to_string() {
        return false;
    }
    if now_secs.abs_diff(ts) > SIGNATURE_REPLAY_WINDOW_SECS as u64 {
        return false;
    }
    let expected = compute_signature(secret, ts, body);
    signatures.into_iter().any(|candidate| {
        candidate.len() == expected.len() && bool::from(candidate.as_bytes().ct_eq(expected.as_bytes()))
    })
}

fn parse_signature_header(header: &str) -> Option<(i64, Vec<&str>)> {
    let mut ts: Option<i64> = None;
    let mut sigs = Vec::new();
    for part in header.split(',').map(str::trim) {
        if let Some(raw_ts) = part.strip_prefix("t=") {
            if ts.is_some() {
                return None;
            }
            ts = Some(raw_ts.parse::<i64>().ok()?);
        } else if let Some(sig) = part.strip_prefix("v1=")
            && !sig.is_empty()
        {
            sigs.push(sig);
        }
    }
    let ts = ts?;
    if sigs.is_empty() { None } else { Some((ts, sigs)) }
}

#[cfg(test)]
mod tests {
    use super::{build_signature_header, verify_signature};

    #[test]
    fn verifies_valid_and_dual_rotation_signatures() {
        let body = r#"{"event":"case.created","resource_id":10}"#;
        let ts = 1_797_690_000;
        let header = build_signature_header("whsec_new", Some("whsec_old"), ts, body);
        assert!(verify_signature("whsec_new", &ts.to_string(), body, &header, ts + 60));
        assert!(verify_signature("whsec_old", &ts.to_string(), body, &header, ts + 60));
        assert!(!verify_signature(
            "whsec_wrong",
            &ts.to_string(),
            body,
            &header,
            ts + 60
        ));
    }

    #[test]
    fn rejects_replay_outside_five_minute_window_and_tampered_body() {
        let body = r#"{"event":"case.created","resource_id":10}"#;
        let ts = 1_797_690_000;
        let header = build_signature_header("whsec_new", None, ts, body);
        assert!(!verify_signature("whsec_new", &ts.to_string(), body, &header, ts + 301));
        assert!(!verify_signature("whsec_new", &ts.to_string(), body, &header, ts - 301));
        assert!(!verify_signature(
            "whsec_new",
            &ts.to_string(),
            r#"{"event":"case.created","resource_id":99}"#,
            &header,
            ts + 10,
        ));
    }

    #[test]
    fn rejects_duplicate_timestamp_and_handles_extreme_timestamps() {
        let body = r#"{"event":"case.created","resource_id":10}"#;
        let ts = 1_797_690_000;
        let sig = super::compute_signature("whsec_new", ts, body);
        let dup_header = format!("t={ts},t={ts},v1={sig}");
        assert!(!verify_signature("whsec_new", &ts.to_string(), body, &dup_header, ts));

        let min_header = build_signature_header("whsec_new", None, i64::MIN, body);
        assert!(!verify_signature(
            "whsec_new",
            &i64::MIN.to_string(),
            body,
            &min_header,
            ts
        ));
    }
}
