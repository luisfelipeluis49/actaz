//! Domicílio Judicial Eletrônico for client companies (#82; #81 J1–J6) over HTTP and the listing job, against the
//! real seeds and a fake API. Expected dates were derived by hand from a printed calendar (TJSP 2027: Thu 25/03 and
//! Fri 26/03 are Holy Thursday and Good Friday); the counting is in each comment.

use std::sync::Arc;

use crate::common::parse::instant;
use app::jobs::SyncDomicilio;
use app::models::deadline::{NewDeadline, create_deadline_for_case_by};
use app::models::domicilio::{
    DomicilioClient, DomicilioCommunication, DomicilioCredential, DomicilioOpening, DomicilioRepresentative,
    DomicilioSecret, OUTCOME_CITATION_NOT_CONFIRMED, OUTCOME_DEADLINE, OUTCOME_PENDING, confirmation_text,
};
use app::models::{
    Contact, Deadline, Firm, FirmUser, LegalCase, Profile, Publication, PublicationDeadline, Task, User,
};
use app::services::domicilio::DomicilioApi;
use app::services::domicilio::fake::{FakeCall, FakeDomicilioApi};
use app::services::domicilio::sync::sync_all;
use app::services::retention;
use app::support::deadlines::{CourtRef, DeadlineKind, DeadlineRequest, LengthUnit, TriggerKind};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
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
    let client = seed_ready_client(firm_a.id, autonomous.id).await?;
    let admin_b = seed_firm_b_admin().await?;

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

/// The client company with its contact, complete checklist, the autonomous lawyer as representative, and credentials.
async fn seed_ready_client(firm_id: i64, autonomous_id: i64) -> laravel::Result<DomicilioClient> {
    let contact = create!(Contact::factory() {
        firm_id: firm_id,
        contact_type: "client",
        name: "Comercial Exemplo",
    })
    .await?;
    let client = create!(DomicilioClient {
        firm_id: firm_id,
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
        firm_id: firm_id,
        domicilio_client_id: client.id,
        user_id: autonomous_id,
        cpf: CPF.to_string(),
        cpf_hint: "25",
    })
    .await?;
    seed_api_credentials(firm_id, client.id).await?;
    Ok(client)
}

async fn seed_api_credentials(firm_id: i64, client_id: i64) -> laravel::Result<()> {
    let secret = DomicilioSecret {
        client_id: "cliente-api".to_string(),
        client_secret: SECRET.to_string(),
    };
    create!(DomicilioCredential {
        firm_id: firm_id,
        domicilio_client_id: client_id,
        secret: Some(secret),
    })
    .await?;
    Ok(())
}

/// Firm B with its own administrator, who must never see firm A's data.
async fn seed_firm_b_admin() -> laravel::Result<User> {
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
    Ok(admin_b)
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

mod access_and_credentials;
mod courts;
mod criminal_citations;
mod failures;
mod kept_deadlines;
mod listing_and_deadlines;
mod moved_while_linking;
mod opening_and_retention;
mod unreadable_case;
mod unreadable_values;
mod without_person;
