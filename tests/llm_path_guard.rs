use std::fs;
use std::path::{Path, PathBuf};

fn collect_rs_files(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        if path.extension().and_then(|s| s.to_str()) == Some("rs") {
            out.push(path.to_path_buf());
        }
        return;
    }
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            collect_rs_files(&entry.path(), out);
        }
    }
}

type Site = (&'static str, &'static str);

/// Files split out of the old `rag/mod.rs`; each keeps the sealed-case assertions of its sanctioned sites.
const RAG_ALLOWLIST: [(&str, &[Site]); 4] = [
    ("src/services/rag/mod.rs", &[]),
    (
        "src/services/rag/search.rs",
        &[
            (
                "AND lc.is_sealed = FALSE",
                "search must pre-filter lc.is_sealed = FALSE",
            ),
            (
                "if case.is_sealed || !LegalCasePolicy::view(user, &case).await",
                "verify_hit_visibility must fail-closed on case.is_sealed",
            ),
        ],
    ),
    (
        "src/services/rag/transcribe.rs",
        &[(
            "AND c.is_sealed = FALSE",
            "transcribe_vault_document must guard c.is_sealed = FALSE",
        )],
    ),
    (
        "src/services/rag/sources.rs",
        &[
            (
                "if case.is_sealed {\n        purge_case(firm_id, case_id).await?;",
                "index_legal_case must check case.is_sealed and purge",
            ),
            (
                "SELECT is_sealed FROM legal_cases WHERE firm_id =",
                "is_case_sealed_or_missing(_in) must check is_sealed",
            ),
        ],
    ),
];

#[test]
fn llm_and_rag_paths_cannot_read_sealed_or_credential_data_outside_allowlist() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let targets = [
        manifest_dir.join("src/services/rag"),
        manifest_dir.join("src/services/agent_routing"),
        manifest_dir.join("src/services/document_validation"),
        manifest_dir.join("src/jobs"),
        manifest_dir.join("src/services/whatsapp"),
        manifest_dir.join("src/services/channel_capture"),
        manifest_dir.join("src/services/agent_runtime/case_context.rs"),
    ];

    let mut files = Vec::new();
    for target in &targets {
        collect_rs_files(target, &mut files);
    }
    assert!(!files.is_empty(), "expected files to scan");

    let always_forbidden = [
        "CourtCredential",
        "court_credentials",
        "sealed_text",
        "secrecy_lift_decision",
    ];
    let case_tokens = ["LegalCase", "legal_cases"];

    for (file, _) in RAG_ALLOWLIST {
        assert!(
            manifest_dir.join(file).exists(),
            "{file} is allowlisted but missing: update RAG_ALLOWLIST"
        );
    }
    let mut rag_text_calls = 0;
    for file in files {
        let rel = file
            .strip_prefix(&manifest_dir)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let content = fs::read_to_string(&file).expect("read source file");

        for token in always_forbidden {
            assert!(
                !content.contains(token),
                "{rel} must never reference {token} (sealed/credential isolation)"
            );
        }

        if let Some(sites) = RAG_ALLOWLIST
            .iter()
            .find(|(file, _)| *file == rel)
            .map(|(_, sites)| sites)
        {
            // Narrow allowlist: only these rag files may query LegalCase / legal_cases, and only to enforce
            // `is_sealed = FALSE` / `case.is_sealed` checks in their sanctioned sites.
            for (needle, why) in *sites {
                assert!(content.contains(needle), "{rel} {why}");
            }
            // Must never call `.text()` on a LegalCase without checking `case.is_sealed` first.
            rag_text_calls += content.matches("case.text()").count();
        } else if rel == "src/services/agent_runtime/case_context.rs" {
            // case_context.rs is the sanctioned LegalCase accessor for agent_runtime and WhatsApp.
            assert!(
                content.contains("LegalCase::is_sealed.eq(false)"),
                "{rel} must filter LegalCase::is_sealed.eq(false) for portal-visible cases"
            );
            assert!(
                content.contains("if legal_case.is_sealed"),
                "{rel} must fail-closed on legal_case.is_sealed"
            );
        } else {
            for token in case_tokens {
                assert!(
                    !content.contains(token),
                    "{rel} must not reference {token} outside the documented allowlist"
                );
            }
        }
    }
    assert!(
        rag_text_calls <= 2,
        "unexpected case.text() calls in rag ({rag_text_calls}); update and audit allowlist"
    );
}
