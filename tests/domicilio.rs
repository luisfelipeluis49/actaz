//! Domicílio Judicial Eletrônico for client companies (#82; #81 J1–J6) over HTTP and the listing job, against the
//! real seeds and a fake API. Expected dates were derived by hand from a printed calendar (TJSP 2027: Thu 25/03 and
//! Fri 26/03 are Holy Thursday and Good Friday); the counting is in each comment.

use std::sync::Arc;

use app::jobs::SyncDomicilio;
use app::models::deadline::{NewDeadline, create_deadline_for_case_by};
use app::models::domicilio::{
    DomicilioClient, DomicilioCommunication, DomicilioCredential, DomicilioOpening, DomicilioRepresentative,
    DomicilioSecret, OUTCOME_CITATION_NOT_CONFIRMED, OUTCOME_DEADLINE, confirmation_text,
};
use app::models::{
    Contact, Deadline, Firm, FirmUser, LegalCase, Profile, Publication, PublicationDeadline, Task, User,
};
use app::seeders;
use app::services::domicilio::DomicilioApi;
use app::services::domicilio::fake::{FakeCall, FakeDomicilioApi};
use app::services::domicilio::sync::sync_all;
use app::services::retention;
use app::support::deadlines::{CourtRef, DeadlineKind, DeadlineRequest, LengthUnit, TriggerKind};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::{self, date};
use serde_json::Value;

const CNJ: &str = "0001234-03.2026.8.26.0100";
const CPF: &str = "52998224725";
const SECRET: &str = "s3gr3d0-do-cliente-nao-revelar";

struct World {
    firm_a: Firm,
    admin: User,
    autonomous: User,
    supervised: User,
    collaborator: User,
    case_a: LegalCase,
    client: DomicilioClient,
    admin_b: User,
    fake: Arc<FakeDomicilioApi>,
}

async fn seeded_user(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

/// Firm A with a ready client company (complete checklist, credentials, the autonomous lawyer as representative)
/// and a case; firm B with its own administrator. The fake API is swapped in.
async fn world(app: &Application) -> laravel::Result<World> {
    app.seed(seeders::database).await;
    let fake = Arc::new(FakeDomicilioApi::default());
    app.swap_as(Arc::clone(&fake) as Arc<dyn DomicilioApi>);

    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin = seeded_user("admin@gammarogoncalves.com.br").await?;
    let autonomous = seeded_user("autonomo@gammarogoncalves.com.br").await?;
    let case_a = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação de cobrança",
        case_number: Some(CNJ.to_string()),
        responsible_user_id: Some(autonomous.id),
    })
    .await?;
    let contact = create!(Contact::factory() {
        firm_id: firm_a.id,
        contact_type: "client",
        name: "Comercial Exemplo",
    })
    .await?;
    let client = create!(DomicilioClient {
        firm_id: firm_a.id,
        contact_id: contact.id,
        cnpj: "11222333000181",
        legal_name: "Comercial Exemplo Ltda.",
        representation_confirmed_on: Some(date(2027, 1, 4)),
        representation_reference: Some("E-mail do cliente de 04/01/2027".to_string()),
        authorization_signed_on: Some(date(2027, 1, 5)),
        authorization_signed_by: Some("Diretora jurídica".to_string()),
        authorization_reference: Some("Termo de autorização nº 1".to_string()),
        dpa_signed_on: Some(date(2027, 1, 5)),
        dpa_reference: Some("Contrato, cláusula 12".to_string()),
        monitoring_enabled: true,
    })
    .await?;
    create!(DomicilioRepresentative {
        firm_id: firm_a.id,
        domicilio_client_id: client.id,
        user_id: autonomous.id,
        cpf: CPF.to_string(),
        cpf_hint: "25",
    })
    .await?;
    let secret = DomicilioSecret {
        client_id: "cliente-api".to_string(),
        client_secret: SECRET.to_string(),
    };
    create!(DomicilioCredential {
        firm_id: firm_a.id,
        domicilio_client_id: client.id,
        secret: secret,
    })
    .await?;

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin-b@outro.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    Ok(World {
        firm_a,
        admin,
        autonomous,
        supervised: seeded_user("supervisionado@gammarogoncalves.com.br").await?,
        collaborator: seeded_user("colaborador@gammarogoncalves.com.br").await?,
        case_a,
        client,
        admin_b,
        fake,
    })
}

fn instant(text: &str) -> Timestamp {
    text.parse().expect("valid timestamp")
}

/// One listing item in the portal's JSON shape, with the links and party data the parser must drop.
fn item(id: &str, kind: &str, sent: &str, days: i64) -> Value {
    json!({
        "numeroComunicacao": id,
        "numeroProcesso": "00012340320268260100",
        "tipoComunicacao": kind,
        "tribunalOrigem": "TJSP",
        "varaJudicial": "1ª Vara Cível",
        "dataComunicacao": sent,
        "prazo": days,
        "tipoPrazo": "DIAS",
        "status": "EM_CURSO",
        "ehComunicacaoPessoal": true,
        "nivelSigilo": "0",
        "linksDocumentos": ["https://tribunal.invalid/nao-guardar"],
        "destinatarios": [{ "nome": "Parte Contrária", "documento": "12345678909" }],
    })
}

async fn communication(source_id: &str) -> DomicilioCommunication {
    DomicilioCommunication::query()
        .filter(DomicilioCommunication::source_id.eq(source_id))
        .first()
        .await
        .expect("query")
        .expect("stored communication")
}

async fn deadlines(case_id: i64) -> Vec<Deadline> {
    Deadline::query()
        .filter(Deadline::legal_case_id.eq(case_id))
        .get()
        .await
        .expect("deadlines")
}

async fn sync(w: &World, today: civil::Date) {
    sync_all(w.fake.as_ref(), today).await.expect("sync");
}

// --- Permissions and firm isolation ------------------------------------------------------------------------------

#[laravel::test]
async fn guests_and_members_without_the_permission_are_kept_out(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;

    app.get("/erp/juridico/domicilio").await.assert_redirect();
    app.get("/erp/juridico/domicilio")
        .acting_as(&w.collaborator)
        .await
        .assert_status(403);
    // The supervised lawyer sees the communications but cannot change the setup.
    app.get("/erp/juridico/domicilio")
        .acting_as(&w.supervised)
        .await
        .assert_inertia()
        .component("Erp/Law/Domicilio/Index")
        .equals("can_manage", false);
    app.put(format!("/erp/juridico/domicilio/{}/monitoramento", w.client.id))
        .acting_as(&w.supervised)
        .json(json!({ "enabled": false }))
        .await
        .assert_status(403);

    Ok(())
}

#[laravel::test]
async fn another_firm_gets_404_for_every_client_and_communication(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)]);
    sync(&w, date(2027, 3, 8)).await;
    let c = communication("C-1").await;
    let client_path = format!("/erp/juridico/domicilio/{}", w.client.id);
    let communication_path = format!("/erp/juridico/domicilio/comunicacoes/{}", c.id);

    app.get(&client_path).acting_as(&w.admin_b).await.assert_status(404);
    app.put(format!("{client_path}/credenciais"))
        .acting_as(&w.admin_b)
        .json(json!({ "client_id": "x", "client_secret": "y" }))
        .await
        .assert_status(404);
    app.delete(format!("{client_path}/credenciais"))
        .acting_as(&w.admin_b)
        .await
        .assert_status(404);
    app.get(&communication_path)
        .acting_as(&w.admin_b)
        .await
        .assert_status(404);
    app.post(format!("{communication_path}/abertura"))
        .acting_as(&w.admin_b)
        .json(json!({ "confirmed": true }))
        .await
        .assert_status(404);
    app.get("/erp/juridico/domicilio")
        .acting_as(&w.admin_b)
        .await
        .assert_inertia()
        .has_count("clients", 0)
        .has_count("communications", 0);
    assert_eq!(w.fake.openings(), 0);

    Ok(())
}

// --- J1: checklist and monitoring --------------------------------------------------------------------------------

#[laravel::test]
async fn monitoring_needs_the_complete_checklist(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let contact = create!(Contact::factory() {
        firm_id: w.firm_a.id,
        contact_type: "client",
    })
    .await?;

    app.post("/erp/juridico/domicilio")
        .acting_as(&w.admin)
        .json(json!({
            "contact_id": contact.id,
            "cnpj": "11.222.333/0001-80",
            "legal_name": "Nova Empresa S.A.",
            "legal_nature": "private",
        }))
        .await
        .assert_invalid(&["cnpj"]);
    app.post("/erp/juridico/domicilio")
        .acting_as(&w.admin)
        .json(json!({
            "contact_id": contact.id,
            "cnpj": "11.444.777/0001-61",
            "legal_name": "Nova Empresa S.A.",
            "legal_nature": "private",
        }))
        .await
        .assert_redirect();
    let client = DomicilioClient::query()
        .filter(DomicilioClient::cnpj.eq("11444777000161"))
        .first()
        .await?
        .expect("client");
    assert!(!client.monitoring_enabled, "off by default");
    let path = format!("/erp/juridico/domicilio/{}", client.id);

    app.put(format!("{path}/monitoramento"))
        .acting_as(&w.admin)
        .json(json!({ "enabled": true }))
        .await
        .assert_invalid(&["enabled"]);

    for (item, signed_by) in [
        ("representation", None),
        ("authorization", Some("Sócio")),
        ("dpa", None),
    ] {
        app.put(format!("{path}/checklist"))
            .acting_as(&w.admin)
            .json(json!({ "item": item, "on": "2026-11-05", "reference": "Documento 1", "signed_by": signed_by }))
            .await
            .assert_redirect();
    }
    // The authorization needs who signed it.
    app.put(format!("{path}/checklist"))
        .acting_as(&w.admin)
        .json(json!({ "item": "authorization", "on": "2026-11-05", "reference": "Documento 1" }))
        .await
        .assert_invalid(&["signed_by"]);
    app.post(format!("{path}/representantes"))
        .acting_as(&w.admin)
        .json(json!({ "user_id": w.autonomous.id, "cpf": "529.982.247-24" }))
        .await
        .assert_invalid(&["cpf"]);
    app.post(format!("{path}/representantes"))
        .acting_as(&w.admin)
        .json(json!({ "user_id": w.autonomous.id, "cpf": "529.982.247-25" }))
        .await
        .assert_redirect();
    app.put(format!("{path}/credenciais"))
        .acting_as(&w.admin)
        .json(json!({ "client_id": "cliente-api", "client_secret": SECRET }))
        .await
        .assert_redirect();
    app.put(format!("{path}/monitoramento"))
        .acting_as(&w.admin)
        .json(json!({ "enabled": true }))
        .await
        .assert_redirect();
    assert!(DomicilioClient::find_or_fail(client.id).await?.monitoring_enabled);

    // Clearing an item turns monitoring off.
    app.put(format!("{path}/checklist"))
        .acting_as(&w.admin)
        .json(json!({ "item": "dpa" }))
        .await
        .assert_redirect();
    assert!(!DomicilioClient::find_or_fail(client.id).await?.monitoring_enabled);

    app.assert_database_has(
        "activity_log",
        json!({ "action": "domicilio.admin.checklist_updated", "subject_id": client.id }),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({ "action": "domicilio.admin.monitoring_changed", "subject_id": client.id }),
    )
    .await;

    Ok(())
}

// --- J6: credentials ---------------------------------------------------------------------------------------------

#[laravel::test]
async fn credentials_are_never_shown_and_revoking_deletes_them(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let path = format!("/erp/juridico/domicilio/{}", w.client.id);

    app.get(&path)
        .acting_as(&w.admin)
        .await
        .assert_dont_see(SECRET)
        .assert_dont_see(CPF)
        .assert_dont_see("529.982.247-25")
        .assert_inertia()
        .equals("credential.present", true)
        .equals("representatives.0.cpf", "***.***.***-25");

    // At rest the secret and the CPF are encrypted.
    let raw: String = db::query!("SELECT coalesce(string_agg(secret, ' | '), '') FROM domicilio_credentials")
        .scalar()
        .await?
        .unwrap_or_default();
    assert!(!raw.contains(SECRET));
    let raw: String = db::query!("SELECT coalesce(string_agg(cpf, ' | '), '') FROM domicilio_representatives")
        .scalar()
        .await?
        .unwrap_or_default();
    assert!(!raw.contains(CPF));

    // Testing the connection stores the tenant and logs only the result.
    app.post(format!("{path}/teste-conexao"))
        .acting_as(&w.admin)
        .await
        .assert_redirect();
    let credential = DomicilioCredential::for_client(w.client.id).await?.expect("credential");
    assert_eq!(credential.test_ok, Some(true));
    assert!(credential.tenant_id.is_some());
    assert_eq!(
        w.fake.calls(),
        vec![FakeCall::Whoami {
            on_behalf_of: CPF.to_string()
        }]
    );

    app.delete(format!("{path}/credenciais"))
        .acting_as(&w.admin)
        .await
        .assert_redirect();
    app.assert_database_count("domicilio_credentials", 0).await;
    assert!(!DomicilioClient::find_or_fail(w.client.id).await?.monitoring_enabled);

    let logs: String = db::query!(
        "SELECT coalesce(string_agg(metadata::text, ' | '), '') FROM activity_log WHERE action LIKE 'domicilio.%'"
    )
    .scalar()
    .await?
    .unwrap_or_default();
    assert!(!logs.is_empty());
    assert!(!logs.contains(SECRET) && !logs.contains(CPF));

    Ok(())
}

#[laravel::test]
async fn ending_the_contract_deletes_the_credentials_at_once(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.put(format!("/erp/juridico/domicilio/{}", w.client.id))
        .acting_as(&w.admin)
        .json(json!({
            "legal_name": w.client.legal_name,
            "legal_nature": "private",
            "contract_ended_on": "2027-02-01",
        }))
        .await
        .assert_redirect();
    app.assert_database_count("domicilio_credentials", 0).await;
    let client = DomicilioClient::find_or_fail(w.client.id).await?;
    assert!(!client.monitoring_enabled);
    assert!(!client.checklist_complete(), "an ended contract is never ready");

    Ok(())
}

// --- J2: the listing job -----------------------------------------------------------------------------------------

#[laravel::test]
async fn the_job_is_off_by_default(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)]);
    app.job(SyncDomicilio::default()).await.assert_succeeded();
    assert!(w.fake.calls().is_empty());
    app.assert_database_count("domicilio_communications", 0).await;

    Ok(())
}

#[laravel::test]
async fn the_listing_stores_metadata_only_and_never_opens(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)]);
    sync(&w, date(2027, 3, 8)).await;

    let c = communication("C-1").await;
    assert_eq!(c.legal_case_id, Some(w.case_a.id), "matched by the CNJ blind index");
    assert_eq!(c.sent_on, date(2027, 3, 8));
    assert!(c.content.is_none());
    assert_eq!(w.fake.openings(), 0);
    let raw: String =
        db::query!("SELECT coalesce(string_agg(source_process, ' | '), '') FROM domicilio_communications")
            .scalar()
            .await?
            .unwrap_or_default();
    assert!(!raw.contains("00012340320268260100"), "encrypted at rest");
    let calls = w.fake.calls();
    assert!(calls.iter().all(|call| match call {
        FakeCall::List { on_behalf_of, .. } | FakeCall::Whoami { on_behalf_of } => on_behalf_of == CPF,
        FakeCall::Open { .. } => false,
    }));

    // No raw JSON, no links, no parties anywhere.
    let row: String =
        db::query!("SELECT coalesce(string_agg(row_to_json(m)::text, ' | '), '') FROM domicilio_communications m")
            .scalar()
            .await?
            .unwrap_or_default();
    assert!(!row.is_empty());
    assert!(!row.contains("tribunal.invalid") && !row.contains("Parte Contrária"));

    // The same item listed again is not duplicated.
    sync(&w, date(2027, 3, 8)).await;
    app.assert_database_count("domicilio_communications", 1).await;

    // A client without the checklist is not listed.
    let mut client = DomicilioClient::find_or_fail(w.client.id).await?;
    update!(client {
        dpa_signed_on: None::<civil::Date>
    })
    .await?;
    let before = w.fake.calls().len();
    sync(&w, date(2027, 3, 9)).await;
    assert_eq!(w.fake.calls().len(), before);

    Ok(())
}

// --- J5: deadlines -----------------------------------------------------------------------------------------------

#[laravel::test]
async fn an_unopened_intimation_gets_the_tacit_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)]);
    app.travel_to(instant("2027-03-18T15:00:00Z"));
    sync(&w, date(2027, 3, 18)).await;
    assert!(deadlines(w.case_a.id).await.is_empty(), "still within the 10 days");

    app.travel_to(instant("2027-03-19T15:00:00Z"));
    sync(&w, date(2027, 3, 19)).await;
    // Sent Mon 08/03/2027; tacit ciência 10 calendar days later, Thu 18/03 (Res. CNJ 455/2022, Art. 20 §3º). Five
    // business days from Fri 19/03: 19 (1), 22 (2), 23 (3), 24 (4); 25 and 26/03 are TJSP holidays; Mon 29/03 (5).
    // Gemini's 25/03 skipped the Holy Week holidays.
    let rows = deadlines(w.case_a.id).await;
    assert_eq!(rows.len(), 1);
    let deadline = &rows[0];
    assert_eq!(deadline.trigger_kind, Some(TriggerKind::TacitElectronic));
    assert_eq!(deadline.fatal_deadline, date(2027, 3, 29));
    let c = communication("C-1").await;
    assert_eq!(c.outcome, OUTCOME_DEADLINE);
    assert_eq!(c.deadline_id, Some(deadline.id));
    assert_eq!(w.fake.openings(), 0);

    Ok(())
}

#[laravel::test]
async fn a_private_citation_not_confirmed_raises_the_alert_and_no_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    app.travel_to(instant("2027-03-11T15:00:00Z"));
    sync(&w, date(2027, 3, 11)).await;
    assert!(
        communication("C-1").await.alert_kind.is_none(),
        "the 3rd business day is still open"
    );

    app.travel_to(instant("2027-03-12T15:00:00Z"));
    sync(&w, date(2027, 3, 12)).await;
    // Sent Mon 08/03/2027: 3 business days are 09, 10, 11/03 (CPC Art. 246 §1º-A); alert on Fri 12/03. The task is
    // due 2 business days later: Mon 15 (1), Tue 16/03/2027 (2).
    let c = communication("C-1").await;
    assert_eq!(c.outcome, OUTCOME_CITATION_NOT_CONFIRMED);
    assert_eq!(c.alert_kind.as_deref(), Some("citation_not_confirmed"));
    assert_eq!(c.suggested_task_due_on, Some(date(2027, 3, 16)));
    assert!(deadlines(w.case_a.id).await.is_empty(), "J4: no deadline");

    app.post(format!("/erp/juridico/domicilio/comunicacoes/{}/tarefa", c.id))
        .acting_as(&w.autonomous)
        .await
        .assert_redirect();
    let task = Task::query()
        .filter(Task::legal_case_id.eq(w.case_a.id))
        .first()
        .await?
        .expect("task");
    assert_eq!(
        task.title,
        "Documentar justa causa para a não confirmação da citação eletrônica (art. 246, § 1º-B, CPC)"
    );
    assert_eq!(task.due_on, Some(date(2027, 3, 16)));

    Ok(())
}

#[laravel::test]
async fn a_citation_confirmed_late_in_the_portal_still_gets_its_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    app.travel_to(instant("2027-03-12T15:00:00Z"));
    sync(&w, date(2027, 3, 12)).await;
    assert_eq!(communication("C-1").await.outcome, OUTCOME_CITATION_NOT_CONFIRMED);

    // The company opens it in the portal on Mon 15/03/2027.
    let mut confirmed = item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15);
    confirmed["status"] = json!("CIENTE");
    confirmed["dataCiente"] = json!("2027-03-15T13:00:00Z");
    w.fake.set_items(vec![confirmed]);
    app.travel_to(instant("2027-03-15T16:00:00Z"));
    sync(&w, date(2027, 3, 15)).await;

    // Confirmed Mon 15/03: 5th business day after it, Mon 22/03 (16, 17, 18, 19, 22), is the first counted day.
    // 22 (1), 23 (2), 24 (3); 25 and 26/03 holidays; 29 (4), 30 (5), 31 (6), 01/04 (7), 02 (8), 05 (9), 06 (10),
    // 07 (11), 08 (12), 09 (13), 12 (14), Tue 13/04/2027 (15).
    let rows = deadlines(w.case_a.id).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].trigger_kind, Some(TriggerKind::ElectronicCitationConfirmed));
    assert_eq!(rows[0].trigger_date, Some(date(2027, 3, 15)));
    assert_eq!(rows[0].fatal_deadline, date(2027, 4, 13));
    let c = communication("C-1").await;
    assert_eq!(c.outcome, OUTCOME_DEADLINE);
    // The J4 alert stays: the fine risk and the justification task remain.
    assert_eq!(c.alert_kind.as_deref(), Some("citation_not_confirmed"));
    assert_eq!(w.fake.openings(), 0);

    Ok(())
}

#[laravel::test]
async fn a_public_entity_citation_gets_the_tacit_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut client = DomicilioClient::find_or_fail(w.client.id).await?;
    update!(client {
        legal_nature: "public".to_string()
    })
    .await?;
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    app.travel_to(instant("2027-03-19T15:00:00Z"));
    sync(&w, date(2027, 3, 19)).await;

    // Tacit ciência Thu 18/03/2027 (Res. CNJ 455/2022, Art. 20 §3º-A). Fifteen business days from Fri 19/03:
    // 19, 22, 23, 24 (4); 25 and 26/03 holidays; 29, 30, 31/03, 01, 02/04 (9); 05–09/04 (14); Mon 12/04/2027 (15).
    let rows = deadlines(w.case_a.id).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].trigger_kind, Some(TriggerKind::TacitElectronic));
    assert_eq!(rows[0].fatal_deadline, date(2027, 4, 12));

    Ok(())
}

// --- J3: "Abrir teor" ---------------------------------------------------------------------------------------------

#[laravel::test]
async fn opening_needs_the_permission_the_confirmation_and_a_representative(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    sync(&w, date(2027, 3, 8)).await;
    let c = communication("C-1").await;
    let path = format!("/erp/juridico/domicilio/comunicacoes/{}/abertura", c.id);

    // The page carries the exact confirmation text (J3).
    app.get(format!("/erp/juridico/domicilio/comunicacoes/{}", c.id))
        .acting_as(&w.autonomous)
        .await
        .assert_inertia()
        .component("Erp/Law/Domicilio/Communication")
        .equals(
            "confirmation_text",
            "Atenção: ao abrir o conteúdo desta citação, será registrada ciência oficial no Domicílio Judicial \
             Eletrônico em nome de Comercial Exemplo Ltda. / CNPJ 11.222.333/0001-81 usando seu CPF, iniciando o \
             prazo processual. Confirma?",
        )
        .equals("content", Value::Null);

    // The supervised lawyer may see it but not open it.
    app.post(&path)
        .acting_as(&w.supervised)
        .json(json!({ "confirmed": true }))
        .await
        .assert_status(403);
    // Without the confirmation nothing is sent.
    app.post(&path)
        .acting_as(&w.autonomous)
        .json(json!({ "confirmed": false }))
        .await
        .assert_invalid(&["confirmed"]);
    // The administrator has the permission but is not a representative of the company.
    app.post(&path)
        .acting_as(&w.admin)
        .json(json!({ "confirmed": true }))
        .await
        .assert_invalid(&["confirmed"]);
    assert_eq!(w.fake.openings(), 0);
    app.assert_database_count("domicilio_openings", 0).await;

    Ok(())
}

#[laravel::test]
async fn opening_a_citation_logs_the_ciencia_and_creates_the_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    sync(&w, date(2027, 3, 8)).await;
    let c = communication("C-1").await;
    let path = format!("/erp/juridico/domicilio/comunicacoes/{}/abertura", c.id);

    app.post(&path)
        .acting_as(&w.autonomous)
        .json(json!({ "confirmed": true }))
        .await
        .assert_redirect()
        .assert_session_has("status", "Ciência registrada e prazo criado.");

    assert!(w.fake.calls().contains(&FakeCall::Open {
        process: "00012340320268260100".to_string(),
        communication: "C-1".to_string(),
        on_behalf_of: CPF.to_string(),
    }));
    let opening = DomicilioOpening::query().first().await?.expect("opening log");
    assert_eq!(opening.user_id, Some(w.autonomous.id));
    assert_eq!(opening.cpf.as_ref().map(|cpf| cpf.as_str()), Some(CPF));
    assert_eq!(opening.user_pseudonym, None);
    assert_eq!(opening.client_cnpj, "11222333000181");
    assert_eq!(opening.source_id, "C-1");
    assert_eq!(opening.communication_type, "citation");
    assert_eq!(opening.opened_at_utc, instant("2027-03-08T15:00:00Z"));
    assert_eq!(opening.court_time_zone, "America/Sao_Paulo");
    assert_eq!(opening.court_local_date, date(2027, 3, 8));
    assert!(opening.court_local_at.starts_with("2027-03-08T12:00:00"));
    assert_eq!(opening.result, "opened");
    assert_eq!(opening.confirmation_text, confirmation_text(&w.client, &c));

    // Citation confirmed Mon 08/03/2027 (CPC Art. 231 IX; engine rule from #103 I5, earlier reading): the 5th
    // business day after it, Mon 15/03, is the first counted day. 15 (1)–19 (5), 22 (6), 23 (7), 24 (8); 25 and
    // 26/03 TJSP holidays; 29 (9), 30 (10), 31 (11), 01/04 (12), 02 (13), 05 (14), Tue 06/04/2027 (15). Gemini's
    // 05/04 did not skip the Quinta-feira Santa.
    let rows = deadlines(w.case_a.id).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].trigger_kind, Some(TriggerKind::ElectronicCitationConfirmed));
    assert_eq!(rows[0].trigger_date, Some(date(2027, 3, 8)));
    assert_eq!(rows[0].fatal_deadline, date(2027, 4, 6));
    let c = communication("C-1").await;
    assert_eq!(c.deadline_id, Some(rows[0].id));
    assert!(c.opened_content().is_some_and(|content| !content.links.is_empty()));

    // A second click opens nothing again.
    app.post(&path)
        .acting_as(&w.autonomous)
        .json(json!({ "confirmed": true }))
        .await
        .assert_invalid(&["confirmed"]);
    assert_eq!(w.fake.openings(), 1);

    // The opening log is append-only.
    assert!(
        db::query!("UPDATE domicilio_openings SET result = 'x'")
            .update()
            .await
            .is_err()
    );
    assert!(db::query!("DELETE FROM domicilio_openings").delete().await.is_err());

    // Removing the member keeps the record of who took ciência, under a pseudonym (#81 I11; ADR 0019).
    let membership = app::models::FirmUser::query()
        .filter(app::models::FirmUser::user_id.eq(w.autonomous.id))
        .first()
        .await?
        .expect("membership");
    app::services::member_removal::remove(&membership).await?;
    let opening = DomicilioOpening::query().first().await?.expect("opening log");
    assert_eq!(opening.user_id, None);
    assert!(opening.cpf.is_none());
    assert!(
        opening
            .user_pseudonym
            .as_deref()
            .is_some_and(|p| p.starts_with(app::services::member_removal::PSEUDONYM_PREFIX))
    );
    assert_eq!(opening.result, "opened");
    assert_eq!(opening.client_cnpj, "11222333000181");

    Ok(())
}

#[laravel::test]
async fn an_opening_paired_with_djen_moves_the_existing_deadline_earlier(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    // The same act published in the DJEN, made available Mon 08/03/2027, with its deadline: published Tue 09/03
    // (first business day after availability), counting from Wed 10/03: 10–12 (3), 15–19 (8), 22, 23, 24 (11); 25
    // and 26/03 holidays; 29, 30, 31/03, 01/04 (15). Fatal Thu 01/04/2027.
    let publication = create!(Publication::factory() {
        firm_id: w.firm_a.id,
        legal_case_id: Some(w.case_a.id),
        source: "djen",
        availability_date: date(2027, 3, 8),
    })
    .await?;
    let djen = create_deadline_for_case_by(
        &w.case_a,
        None,
        NewDeadline {
            title: "Prazo da publicação".to_string(),
            assignee_id: Some(w.autonomous.id),
            request: DeadlineRequest {
                kind: DeadlineKind::Procedural,
                trigger_kind: TriggerKind::Availability,
                trigger_date: date(2027, 3, 8),
                length: 15,
                unit: LengthUnit::BusinessDays,
                doubled_reason: None,
                substantive_nature: None,
                court: CourtRef::parse("8.26").expect("court"),
                soft_offset_days: 2,
                alternate_trigger: None,
            },
        },
    )
    .await?;
    assert_eq!(djen.fatal_deadline, date(2027, 4, 1));
    create!(PublicationDeadline {
        firm_id: w.firm_a.id,
        publication_id: publication.id,
        deadline_id: djen.id,
    })
    .await?;

    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 15)]);
    sync(&w, date(2027, 3, 8)).await;
    let c = communication("C-1").await;
    app.post(format!("/erp/juridico/domicilio/comunicacoes/{}/abertura", c.id))
        .acting_as(&w.autonomous)
        .json(json!({ "confirmed": true }))
        .await
        .assert_redirect();

    // Intimation opened Mon 08/03 (CPC Art. 231 V): counting from Tue 09/03: 09–12 (4), 15–19 (9), 22, 23, 24 (12);
    // 25 and 26/03 holidays; 29, 30, Wed 31/03/2027 (15). Earlier than the DJEN date, so it wins (#103 F3); the DJEN
    // deadline is updated, not duplicated.
    let rows = deadlines(w.case_a.id).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, djen.id);
    assert_eq!(rows[0].fatal_deadline, date(2027, 3, 31));
    assert_eq!(communication("C-1").await.deadline_id, Some(djen.id));

    Ok(())
}

// --- Sealed cases and retention ----------------------------------------------------------------------------------

#[laravel::test]
async fn a_communication_of_a_sealed_case_follows_the_case_visibility(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut case = LegalCase::find_or_fail(w.case_a.id).await?;
    update!(case {
        is_sealed: true,
        strict_seal: true
    })
    .await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)]);
    sync(&w, date(2027, 3, 8)).await;
    let c = communication("C-1").await;
    assert_eq!(c.legal_case_id, Some(w.case_a.id));

    app.get(format!("/erp/juridico/domicilio/comunicacoes/{}", c.id))
        .acting_as(&w.supervised)
        .await
        .assert_status(404);
    app.get("/erp/juridico/domicilio")
        .acting_as(&w.supervised)
        .await
        .assert_inertia()
        .has_count("communications", 0);
    // Owners and administrators see every case (ADR 0017).
    app.get(format!("/erp/juridico/domicilio/comunicacoes/{}", c.id))
        .acting_as(&w.admin)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn retention_deletes_communications_five_years_after_the_case_is_archived(
    app: Application,
) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    w.fake
        .set_items(vec![item("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)]);
    sync(&w, date(2027, 3, 8)).await;
    let c = communication("C-1").await;
    app.post(format!("/erp/juridico/domicilio/comunicacoes/{}/abertura", c.id))
        .acting_as(&w.autonomous)
        .json(json!({ "confirmed": true }))
        .await
        .assert_redirect();
    app.assert_database_count("domicilio_openings", 1).await;

    let mut case = LegalCase::find_or_fail(w.case_a.id).await?;
    update!(case {
        status: "archived".to_string(),
        closed_on: Some(date(2027, 3, 10))
    })
    .await?;

    // Still within the 5 years.
    let report = retention::purge(date(2032, 3, 10)).await?;
    assert_eq!(report.domicilio_communications_deleted, 0);

    let report = retention::purge(date(2032, 3, 11)).await?;
    assert_eq!(report.domicilio_communications_deleted, 1);
    assert_eq!(report.domicilio_openings_deleted, 1);
    app.assert_database_count("domicilio_communications", 0).await;
    app.assert_database_count("domicilio_openings", 0).await;

    Ok(())
}
