use std::fs;
use std::path::{Path, PathBuf};

use app::models::{Firm, FirmUser, Profile, User};
use app::services::document_templates::versioning::ClauseInput;
use laravel::db;
use laravel::model::create;

mod clause_versions;
mod erasure;
mod generation;
mod starter_content;

struct Fixture {
    firm: Firm,
    admin: User,
    collaborator: User,
    supervised: User,
    foreign_admin: User,
    foreign_firm: Firm,
}

async fn user_by_email(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

async fn fixture() -> laravel::Result<Fixture> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user_by_email("admin@gammarogoncalves.com.br").await?;
    let collaborator = user_by_email("colaborador@gammarogoncalves.com.br").await?;
    let supervised = user_by_email("supervisionado@gammarogoncalves.com.br").await?;

    let foreign_firm = create!(Firm::factory() {
        name: "Outro Escritório Modelos",
        slug: "outro-escritorio-modelos",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    let foreign_admin = create!(User::factory() {
        name: "Admin Externo Modelos",
        email: "admin-modelos@outro.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: foreign_firm.id,
        user_id: foreign_admin.id,
        profile_id: admin_profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;

    Ok(Fixture {
        firm,
        admin,
        collaborator,
        supervised,
        foreign_admin,
        foreign_firm,
    })
}

fn clause_input<'a>(title: &'a str, body: &'a str) -> ClauseInput<'a> {
    ClauseInput {
        category: "foro",
        title,
        tags: "teste",
        applies_to: None,
        body,
        change_note: Some("inicial"),
    }
}

async fn clause_version_count(firm_id: i64, clause_id: i64) -> laravel::Result<i64> {
    let row = db::query!(
        "SELECT count(*) FROM document_clause_versions WHERE firm_id = {firm_id} AND clause_id = {clause_id}"
    )
    .scalar::<i64>()
    .await?;
    Ok(row.unwrap_or(0))
}

async fn latest_version_id(firm_id: i64, template_id: i64) -> laravel::Result<i64> {
    db::query!(
        "SELECT id FROM document_template_versions WHERE firm_id = {firm_id} AND template_id = {template_id}
         ORDER BY id DESC LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

async fn publication_count(firm_id: i64, template_id: i64) -> laravel::Result<i64> {
    let row = db::query!(
        "SELECT count(*) FROM document_template_publications WHERE firm_id = {firm_id} AND template_id = {template_id}"
    )
    .scalar::<i64>()
    .await?;
    Ok(row.unwrap_or(0))
}

async fn draft_count(firm_id: i64, case_id: i64) -> laravel::Result<i64> {
    let row = db::query!(
        "SELECT count(*) FROM vault_documents
         WHERE firm_id = {firm_id} AND legal_case_id = {case_id}
           AND lifecycle_state = 'rascunho' AND confidentiality_level = 'confidencial'"
    )
    .scalar::<i64>()
    .await?;
    Ok(row.unwrap_or(0))
}

async fn all_drafts_for_case(firm_id: i64, case_id: i64) -> laravel::Result<i64> {
    let row =
        db::query!("SELECT count(*) FROM vault_documents WHERE firm_id = {firm_id} AND legal_case_id = {case_id}")
            .scalar::<i64>()
            .await?;
    Ok(row.unwrap_or(0))
}

/// Every `.rs` file below `dir`, recursively, so submodule directories stay covered.
fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("module directory exists").flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn document_template_modules_make_no_model_or_agent_calls() {
    // ADR 0066: no LLM calls in this issue. Scan the module source for agent, model, and RAG paths.
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/services/document_templates");
    let forbidden = [
        "gemini",
        "openai",
        "llm",
        "agents::",
        "agent_runtime",
        "rag::",
        "anthropic",
    ];
    let mut sources = Vec::new();
    rust_sources(&dir, &mut sources);
    let scanned = sources.len();
    for path in &sources {
        let source = fs::read_to_string(path).expect("readable source").to_lowercase();
        for token in forbidden {
            assert!(!source.contains(token), "{} must not reference {token}", path.display());
        }
    }
    assert!(scanned >= 10, "expected the document template modules to be scanned");
    assert!(
        sources.iter().any(|p| p.ends_with("versioning/clauses.rs")),
        "the versioning submodules must be scanned too"
    );
}
