//! `listar_vencimentos`: documents and contracts with a due date, without those of sealed cases or secret documents.

use super::{
    Desk, WEDNESDAY, assert_not_disclosed, case_and_client, listed_and_restricted, sealed_case, setup_firm_and_admin,
};
use crate::common::encrypted::{PLACEHOLDER, lose};
use crate::common::members::member_with_permissions;
use crate::common::parse::{date, instant};
use app::models::document_obligation::KIND_VALIDADE_PROCURACAO;
use app::models::{Firm, LEVEL_NORMAL, LEVEL_SIGILOSO, User};
use app::services::document_obligations::{self, NewObligation};
use app::services::vault::{self, NewDocument};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const TOOL: &str = "listar_vencimentos";

/// What an obligation is linked to.
#[derive(Default)]
struct Links {
    case_id: Option<i64>,
    contact_id: Option<i64>,
    document_id: Option<i64>,
}

async fn seed(firm_id: i64, admin: &User, title: &str, due_on: &str, links: Links) -> laravel::Result<i64> {
    let obligation = NewObligation {
        kind: KIND_VALIDADE_PROCURACAO,
        title,
        notes: Some("Observação interna"),
        legal_case_id: links.case_id,
        contact_id: links.contact_id,
        vault_document_id: links.document_id,
        due_on: date(due_on),
        recurrence_kind: "none",
        recurrence_interval_days: None,
        recurrence_ends_on: None,
        lead_days: &[1, 7],
        responsible_user_id: Some(admin.id),
    };
    document_obligations::create(firm_id, admin.id, obligation).await
}

async fn store_document(firm_id: i64, case_id: Option<i64>, level: &str) -> laravel::Result<i64> {
    let document = NewDocument {
        title: "Laudo",
        kind: "other",
        legal_case_id: case_id,
        contact_id: None,
        uploaded_by_id: None,
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: false,
    };
    let pdf = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF".to_vec();
    let id = Box::pin(vault::store_bytes(firm_id, document, pdf)).await?.id;
    query!("UPDATE vault_documents SET confidentiality_level = {level} WHERE id = {id}")
        .update()
        .await?;
    Ok(id)
}

fn titles(result: &Value) -> Vec<&str> {
    let rows = result["obligations"].as_array().expect("obligations");
    rows.iter().filter_map(|row| row["title"].as_str()).collect()
}

#[laravel::test]
async fn lists_overdue_and_coming_obligations(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let (case, client) = case_and_client(firm.id).await?;
    let links = Links {
        case_id: Some(case.id),
        contact_id: Some(client.id),
        document_id: None,
    };
    let overdue = seed(firm.id, &admin, "Procuração da Marina", "2029-03-10", links).await?;
    seed(firm.id, &admin, "Certidão negativa", "2029-04-13", Links::default()).await?;
    let closed = seed(firm.id, &admin, "Já cumprida", "2029-03-15", Links::default()).await?;
    query!("UPDATE document_obligations SET status = 'cumprida' WHERE id = {closed}")
        .update()
        .await?;
    let desk = Desk::open(&firm, &admin).await?;

    let output = desk.expect("ok", TOOL, json!({})).await?;
    let first = json!({
        "source_ref": format!("vencimento:{overdue}"),
        "id": overdue,
        "kind": "Validade de procuração",
        "title": "Procuração da Marina",
        "due_on": "2029-03-10",
        "overdue": true,
        "assigned_to_user": true,
        "legal_case_id": case.id,
        "case_title": "Ação de despejo",
    });
    assert_eq!(output.result["obligations"][0], first);
    assert_eq!(titles(&output.result), ["Procuração da Marina", "Certidão negativa"]);
    assert_not_disclosed(&output, &["Observação interna"]);
    assert_eq!(output.touched_case_ids, [case.id]);
    assert_eq!(output.touched_sources, [("contact".to_string(), client.id, None)]);
    Ok(())
}

#[laravel::test]
async fn looks_thirty_days_ahead_or_as_many_as_asked(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    for due_on in ["2029-04-13", "2029-04-14", "2029-09-10", "2029-09-11"] {
        seed(firm.id, &admin, due_on, due_on, Links::default()).await?;
    }
    let desk = Desk::open(&firm, &admin).await?;
    for (arguments, expected) in [(json!({}), 1), (json!({ "days": 31 }), 2), (json!({ "days": 180 }), 3)] {
        let output = desk.expect("ok", TOOL, arguments).await?;
        assert_eq!(listed_and_restricted(&output), (expected, 0));
    }
    for days in [0, 181] {
        desk.expect("error", TOOL, json!({ "days": days })).await?;
    }
    Ok(())
}

#[laravel::test]
async fn sealed_cases_and_secret_documents_are_only_counted(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let sealed = Links {
        case_id: Some(sealed_case(firm.id).await?.id),
        ..Links::default()
    };
    seed(firm.id, &admin, "Procuração em segredo", "2029-03-20", sealed).await?;
    let secret = Links {
        document_id: Some(store_document(firm.id, None, LEVEL_SIGILOSO).await?),
        ..Links::default()
    };
    seed(firm.id, &admin, "Laudo reservado", "2029-03-20", secret).await?;

    let desk = Desk::open(&firm, &admin).await?;
    let output = desk.expect("ok", TOOL, json!({})).await?;
    assert_eq!(listed_and_restricted(&output), (0, 2));
    assert_not_disclosed(&output, &["em segredo", "reservado", "2029-03-20"]);
    assert!(output.touched_case_ids.is_empty() && output.touched_sources.is_empty());

    // Someone who may see neither the case nor the document is not even told how many there are.
    let member = member_with_permissions(&firm, &["agentes.usar"]).await?;
    let desk = Desk::open(&firm, &member).await?;
    let output = desk.expect("ok", TOOL, json!({})).await?;
    assert_eq!(listed_and_restricted(&output), (0, 0));
    Ok(())
}

/// An obligation may name a document without naming the document's case, so that case decides too.
#[laravel::test]
async fn an_obligation_follows_the_case_of_its_document(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let sealed = sealed_case(firm.id).await?;
    let (case, _) = case_and_client(firm.id).await?;
    let in_sealed = store_document(firm.id, Some(sealed.id), LEVEL_NORMAL).await?;
    let in_open = store_document(firm.id, Some(case.id), LEVEL_NORMAL).await?;
    for (title, document) in [("Laudo do menor", in_sealed), ("Laudo de vistoria", in_open)] {
        let links = Links {
            document_id: Some(document),
            ..Links::default()
        };
        seed(firm.id, &admin, title, "2029-03-20", links).await?;
    }

    let desk = Desk::open(&firm, &admin).await?;
    let output = desk.expect("ok", TOOL, json!({})).await?;
    assert_eq!(titles(&output.result), ["Laudo de vistoria"]);
    assert_eq!(listed_and_restricted(&output), (1, 1));
    assert_not_disclosed(&output, &["Laudo do menor"]);
    assert_eq!(output.touched_case_ids, [case.id]);
    let read = ("vault_document".to_string(), in_open, Some(case.id));
    assert_eq!(output.touched_sources, [read]);
    Ok(())
}

/// The module has no permission of its own; it asks for an active membership, and lists one firm's rows only.
#[laravel::test]
async fn only_members_of_the_firm_get_its_obligations(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    seed(firm.id, &admin, "Contrato vizinho", "2029-03-20", Links::default()).await?;
    let other_firm = create!(Firm::factory() {}).await?;
    let neighbour = member_with_permissions(&other_firm, &["agentes.usar"]).await?;
    let desk = Desk::open(&other_firm, &neighbour).await?;
    let output = desk.expect("ok", TOOL, json!({})).await?;
    assert_eq!(listed_and_restricted(&output), (0, 0));
    let desk = Desk::open(&firm, &neighbour).await?;
    desk.expect("denied", TOOL, json!({})).await?;
    Ok(())
}

/// The words of a page about a lost text are no title: the assistant would repeat them as one (#519).
#[laravel::test]
async fn a_lost_title_goes_to_no_model(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let id = seed(firm.id, &admin, "Certidão perdida", "2029-04-13", Links::default()).await?;
    lose("document_obligations", "title_encrypted", id).await?;
    let desk = Desk::open(&firm, &admin).await?;

    let output = desk.expect("ok", TOOL, json!({})).await?;

    assert_eq!(titles(&output.result), ["sem título"]);
    assert_not_disclosed(&output, &[PLACEHOLDER]);
    Ok(())
}
