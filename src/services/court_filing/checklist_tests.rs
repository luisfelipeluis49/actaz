use super::*;

#[test]
fn classifies_major_brazilian_courts_deterministically() {
    let tjsp = CnjNumber::parse("1000123-35.2024.8.26.0100").unwrap();
    assert_eq!(profile_for_cnj(&tjsp).court_system, "esaj");
    assert_eq!(profile_for_cnj(&tjsp).max_single_file_bytes, 30 * MIB);

    let trt2 = CnjNumber::parse("0001234-32.2023.5.02.0001").unwrap();
    assert_eq!(profile_for_cnj(&trt2).court_system, "pje");
    assert_eq!(profile_for_cnj(&trt2).max_single_file_bytes, 5 * MIB);

    let stf = CnjNumber::parse("0000001-47.2010.1.00.0000").unwrap();
    assert_eq!(profile_for_cnj(&stf).court_system, "stf");
    assert_eq!(profile_for_cnj(&stf).max_single_file_bytes, 30 * MIB);
}

#[test]
fn preflight_rejects_invalid_cnj_non_pdf_petition_and_oversized_files() {
    let bad_cnj = evaluate_preflight("1000123-00.2024.8.26.0100", "manifestacao", &[], false);
    assert!(!bad_cnj.passed);

    let non_pdf = PreflightAttachmentInput {
        position: 1,
        role: "petition".to_string(),
        mime_type: "image/png".to_string(),
        size_bytes: 1024,
        document_sha256: "abc".to_string(),
    };
    let report = evaluate_preflight("0001234-32.2023.5.02.0001", "manifestacao", &[non_pdf], false);
    assert!(!report.passed);

    let oversized_pje = PreflightAttachmentInput {
        position: 1,
        role: "petition".to_string(),
        mime_type: "application/pdf".to_string(),
        size_bytes: 6 * MIB,
        document_sha256: "def".to_string(),
    };
    let report = evaluate_preflight("0001234-32.2023.5.02.0001", "manifestacao", &[oversized_pje], false);
    assert!(!report.passed);
}

#[test]
fn manifest_sha256_is_deterministic_and_sensitive_to_changes() {
    let a = PreflightAttachmentInput {
        position: 1,
        role: "petition".to_string(),
        mime_type: "application/pdf".to_string(),
        size_bytes: 2048,
        document_sha256: "111".to_string(),
    };
    let b = PreflightAttachmentInput {
        position: 2,
        role: "evidence".to_string(),
        mime_type: "application/pdf".to_string(),
        size_bytes: 4096,
        document_sha256: "222".to_string(),
    };
    let h1 = compute_manifest_sha256("10001233520248260100", "8.26", "manifestacao", &[a.clone(), b.clone()]);
    let h2 = compute_manifest_sha256("10001233520248260100", "8.26", "manifestacao", &[b.clone(), a.clone()]);
    let h3 = compute_manifest_sha256("10001233520248260100", "8.26", "manifestacao", std::slice::from_ref(&a));
    let h4 = compute_manifest_sha256("10001242020248260100", "8.26", "manifestacao", &[a, b]);
    assert_eq!(h1, h2);
    assert_ne!(h1, h3);
    assert_ne!(h1, h4);
}

#[test]
fn confirmed_v2_manifest_commits_to_instance_and_secrecy() {
    let att = ConfirmedAttachmentInput {
        position: 1,
        role: "petition".to_string(),
        document_sha256: "111".to_string(),
        size_bytes: 2048,
        confidentiality_level: "normal".to_string(),
    };
    let first = compute_confirmed_manifest_sha256(
        "00012343220235020001",
        "5.02",
        "manifestacao",
        false,
        "normal",
        Some("first"),
        std::slice::from_ref(&att),
    );
    let second = compute_confirmed_manifest_sha256(
        "00012343220235020001",
        "5.02",
        "manifestacao",
        false,
        "normal",
        Some("second"),
        std::slice::from_ref(&att),
    );
    let sealed = compute_confirmed_manifest_sha256(
        "00012343220235020001",
        "5.02",
        "manifestacao",
        true,
        "sigiloso",
        Some("first"),
        &[att],
    );
    assert_ne!(first, second);
    assert_ne!(first, sealed);
}
