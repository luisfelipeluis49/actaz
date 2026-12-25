#[test]
fn agent_runtime_only_accesses_cases_through_case_context() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/services/agent_runtime");
    let (mut file_count, mut stack) = (0, vec![std::path::PathBuf::from(dir)]);
    while let Some(path) = stack.pop() {
        if path.is_dir() {
            stack.extend(std::fs::read_dir(&path).unwrap().flatten().map(|e| e.path()));
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let source = std::fs::read_to_string(&path).expect("read source");
        file_count += 1;
        for word in [
            "CourtCredential",
            "court_credential",
            "sealed_text",
            "secrecy_lift_decision",
        ] {
            assert!(!source.contains(word), "{name} must not reference {word} (§5.3)");
        }

        if name != "case_context.rs" {
            for word in ["LegalCase", "legal_cases", ".text()"] {
                assert!(
                    !source.contains(word),
                    "{name} must access cases only through case_context.rs (found {word})"
                );
            }
        }
    }
    assert_eq!(file_count, 49);
}
