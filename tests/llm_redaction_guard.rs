//! Structural guard for the PII redaction gate (#213, ADR 0075): the only way to a production Gemini provider
//! is the wrapping factory, and the Gemini endpoint lives in one file.

use std::fs;
use std::path::{Path, PathBuf};

const FACTORY: &str = "src/services/pii_redaction/factory.rs";
const GEMINI: &str = "src/services/agents/gemini.rs";

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read dir").flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// `(relative path, content)` of every file under `src/`.
fn sources() -> Vec<(String, String)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    assert!(files.len() > 100, "expected the whole source tree");
    files
        .into_iter()
        .map(|path| {
            let rel = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
            (rel, fs::read_to_string(&path).expect("read source"))
        })
        .collect()
}

fn source_of(file: &str) -> String {
    sources().into_iter().find(|(rel, _)| rel == file).expect(file).1
}

fn files_containing(needle: &str) -> Vec<String> {
    sources()
        .into_iter()
        .filter(|(_, text)| text.contains(needle))
        .map(|(rel, _)| rel)
        .collect()
}

#[test]
fn gemini_provider_is_built_only_in_the_redacting_factory() {
    let mut users = files_containing("GeminiProvider");
    users.sort();
    assert_eq!(users, vec![GEMINI.to_string(), FACTORY.to_string()]);
    assert_eq!(
        files_containing("GeminiProvider::with_transport"),
        vec![FACTORY.to_string()]
    );
}

#[test]
fn the_gemini_endpoint_appears_only_in_gemini_rs() {
    assert_eq!(
        files_containing("generativelanguage.googleapis.com"),
        vec![GEMINI.to_string()]
    );
}

#[test]
fn runtime_overrides_are_wrapped_before_use() {
    for job in [
        "src/jobs/run_agent_session.rs",
        "src/jobs/validate_document_requirement.rs",
        "src/jobs/process_whatsapp_webhook.rs",
    ] {
        let text = sources().into_iter().find(|(rel, _)| rel == job).expect(job).1;
        assert!(
            text.contains("factory::resolve"),
            "{job} must wrap the RuntimeLlmOverride provider"
        );
    }
}

#[test]
fn the_factory_returns_wrapped_providers_only() {
    let text = sources().into_iter().find(|(rel, _)| rel == FACTORY).unwrap().1;
    assert!(text.contains("Some(wrap(Arc::new(provider)))"));
    assert!(!text.contains("-> GeminiProvider") && !text.contains("-> Option<GeminiProvider>"));
}

#[test]
fn the_agents_directory_keeps_exactly_two_files() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/services/agents");
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
}

fn gate_sources() -> Vec<(String, String)> {
    sources()
        .into_iter()
        .filter(|(rel, _)| rel.starts_with("src/services/pii_redaction/"))
        .collect()
}

#[test]
fn the_gate_never_logs_or_prints() {
    for (rel, text) in gate_sources() {
        for banned in [
            "tracing::",
            "log::",
            "println!",
            "eprintln!",
            "dbg!",
            "format!(\"{:?}\"",
            "{map:?}",
        ] {
            assert!(
                !text.contains(banned),
                "{rel} must not use `{banned}`: the map and prompts are never logged"
            );
        }
    }
}

#[test]
fn the_map_cannot_be_formatted_cloned_or_serialised() {
    let map = source_of("src/services/pii_redaction/map.rs");
    let declaration = map.split("pub struct PlaceholderMap").next().unwrap();
    let derives = declaration.rsplit("#[").next().unwrap_or_default();
    for forbidden in ["Debug", "Clone", "Serialize"] {
        assert!(
            !derives.contains(forbidden),
            "PlaceholderMap must not derive {forbidden}"
        );
    }
}

#[test]
fn only_the_gate_and_the_factory_decide_what_the_provider_sees() {
    // No path builds a provider by hand: the three jobs and the site handler obtain it from the factory.
    for file in [
        "src/jobs/run_agent_session.rs",
        "src/jobs/process_whatsapp_webhook.rs",
        "src/jobs/validate_document_requirement.rs",
        "src/http/handlers/site/chatbot.rs",
        "src/services/rag/mod.rs",
    ] {
        let text = sources().into_iter().find(|(rel, _)| rel == file).expect(file).1;
        assert!(
            text.contains("pii_redaction::factory"),
            "{file} must build its provider through the factory"
        );
    }
}

#[test]
fn no_log_macro_in_the_llm_provider_or_runtime_code_can_carry_a_prompt() {
    // No log capture exists in the test harness, so the rule is structural: the code that handles prompts,
    // tool results and model output has no logging calls at all (ids-only logging lives elsewhere).
    for (rel, text) in sources() {
        let handles_prompts = rel.starts_with("src/services/agents/") || rel.starts_with("src/services/agent_runtime/");
        if handles_prompts {
            for banned in ["tracing::", "log::", "println!", "eprintln!", "dbg!"] {
                assert!(
                    !text.contains(banned),
                    "{rel} must not log (`{banned}`): prompts and responses never reach logs"
                );
            }
        }
    }
}
