#[test]
fn agent_routing_cannot_reach_case_or_credential_data() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/services/agent_routing");
    let mut file_count = 0usize;
    for entry in std::fs::read_dir(dir).expect("agent_routing dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
            continue;
        }
        file_count += 1;
        let source = std::fs::read_to_string(&path).expect("read routing source");
        for forbidden in [
            "LegalCase",
            "legal_cases",
            "CourtCredential",
            "court_credentials",
            "sealed_text",
            "secrecy_lift_decision",
        ] {
            assert!(
                !source.contains(forbidden),
                "forbidden identifier {forbidden} in {}",
                path.display()
            );
        }
    }
    assert!(file_count >= 1);
}
