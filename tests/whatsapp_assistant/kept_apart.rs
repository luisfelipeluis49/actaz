//! `confidencial` cases stay out of the WhatsApp assistant (#519, ADR 0060): not in the prompt, not in the answer.

use app::models::{Contact, Deadline, DocumentRequirement, Firm, LegalCase, Publication, User};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, FakeLlmProvider, LlmError, LlmProvider,
};
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClientOverride};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;
use std::sync::Arc;

use super::{
    ScriptedProvider, app_with_whatsapp_and_gemini, completion, connect_whatsapp, crm_task_count, deliver_webhook,
    enable_firm_ai, seed_case, seed_client, seed_portal_access, seed_user_with_permission, webhook_payload,
};

const PHONE: &str = "5511966665555";
const NOTE: &str = "nem tudo pode ser tratado pelo WhatsApp";
const ANSWER: &str = r#"{"reply":"Seu processo está em andamento.","handover":false,"confidence":"high"}"#;

struct Talk {
    app: Application,
    firm: Firm,
    admin: User,
    client: Contact,
    whatsapp: Arc<FakeWhatsappClient>,
}

impl Talk {
    async fn start(app: Application) -> laravel::Result<Self> {
        let whatsapp = Arc::new(FakeWhatsappClient::new("verify-secret"));
        app.swap(WhatsappClientOverride(Some(whatsapp.clone())));
        let mut firm = create!(Firm::factory() {}).await?;
        let admin = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
        enable_firm_ai(&mut firm, admin.id, None).await?;
        connect_whatsapp(firm.id, "waba-ka", "pn-ka", "tok", "verify-secret").await?;
        let client = seed_client(firm.id, "Carlos Cliente", "+55 11 96666-5555").await?;
        seed_portal_access(firm.id, client.id, "ativo").await?;
        Ok(Self {
            app,
            firm,
            admin,
            client,
            whatsapp,
        })
    }

    /// The client writes; returns the prompt of the model and the answer that went out.
    async fn asks(&self, number: i64, text: &str, reply: &str) -> (String, String) {
        let model = Arc::new(ScriptedProvider::new([Ok(completion(reply))]));
        let answer = self.asks_model(number, text, model.clone()).await;
        let requests = model.requests();
        assert_eq!(requests.len(), 1);
        (serde_json::to_string(&requests[0]).unwrap(), answer)
    }

    async fn asks_model(&self, number: i64, text: &str, model: Arc<dyn LlmProvider>) -> String {
        self.app.swap(RuntimeLlmOverride(Some(model)));
        let now = laravel::now().timestamp().as_second() + number;
        let body = webhook_payload("pn-ka", &format!("wamid.ka{number}"), PHONE, text, now);
        deliver_webhook(&self.app, body).await;
        self.whatsapp.sent.lock().unwrap().last().unwrap().body.clone()
    }

    /// A released case with one of each thing that a client can see, all marked with `mark`.
    async fn case(&self, mark: &str, level: &str) -> laravel::Result<LegalCase> {
        let summary = format!("{mark}-resumo");
        let case = seed_case(self.firm.id, self.client.id, &format!("{mark}-titulo"), Some(&summary)).await?;
        let (number, court) = (format!("{mark}-numero"), format!("{mark}-tribunal"));
        laravel::db::query!(
            "UPDATE legal_cases SET confidentiality_level = {level}, case_number = {number}, court = {court}
             WHERE id = {case.id}"
        )
        .update()
        .await?;
        self.movement(case.id, mark).await?;
        self.deadline_and_request(case.id, mark).await?;
        Ok(case)
    }

    async fn movement(&self, case_id: i64, mark: &str) -> laravel::Result<()> {
        let now = laravel::now().timestamp();
        create!(Publication {
            firm_id: self.firm.id,
            source: "djen".to_string(),
            source_id: format!("pub-{mark}"),
            tribunal: "TJSP".to_string(),
            availability_date: civil::date(2026, 12, 1),
            raw_text: "Texto técnico".to_string(),
            raw_payload: serde_json::json!({}),
            content_sha256: format!("sha-{mark}"),
            status: "matched".to_string(),
            legal_case_id: Some(case_id),
            first_seen_at: now,
            last_seen_at: now,
            portal_visible: true,
            portal_summary_encrypted: Some(format!("{mark}-explicacao")),
            portal_summary_approved_by_id: Some(self.admin.id),
            portal_summary_approved_at: Some(now),
        })
        .await?;
        Ok(())
    }

    async fn deadline_and_request(&self, case_id: i64, mark: &str) -> laravel::Result<()> {
        create!(Deadline {
            firm_id: self.firm.id,
            legal_case_id: case_id,
            kind: "procedural".to_string(),
            title: format!("{mark}-audiencia"),
            soft_deadline: civil::date(2026, 12, 5),
            fatal_deadline: civil::date(2026, 12, 10),
            portal_visible: true,
        })
        .await?;
        create!(DocumentRequirement {
            firm_id: self.firm.id,
            legal_case_id: case_id,
            contact_id: self.client.id,
            expected_kind: "comprovante_residencia".to_string(),
            label_encrypted: format!("{mark}-documento"),
            portal_instruction_encrypted: Some(format!("{mark}-instrucao")),
            status: "pendente".to_string(),
            manual_validation: false,
            portal_requested: true,
        })
        .await?;
        Ok(())
    }
}

async fn set_level(case_id: i64, level: &str) -> laravel::Result<()> {
    laravel::db::query!("UPDATE legal_cases SET confidentiality_level = {level} WHERE id = {case_id}")
        .update()
        .await?;
    Ok(())
}

const PARTS: [&str; 8] = [
    "titulo",
    "resumo",
    "numero",
    "tribunal",
    "explicacao",
    "audiencia",
    "documento",
    "instrucao",
];

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn a_confidencial_case_changes_nothing_in_the_prompt(app: Application) -> laravel::Result<()> {
    let talk = Talk::start(app).await?;
    talk.case("ABERTO", "normal").await?;
    let (before, answer) = talk.asks(1, "Como está meu processo?", ANSWER).await;
    for part in PARTS {
        assert!(before.contains(&format!("ABERTO-{part}")), "{part}");
    }
    assert_eq!(answer, "Seu processo está em andamento.", "a client without such cases");

    talk.case("RESERVADO", "confidencial").await?;
    let (after, answer) = talk.asks(2, "Como está meu processo?", ANSWER).await;

    assert_eq!(before, after, "the model cannot tell that there is another case");
    assert!(!after.contains("RESERVADO"));
    assert!(answer.starts_with("Seu processo está em andamento.\n\n"), "{answer}");
    assert!(answer.contains(NOTE) && answer.contains("/portal/entrar") && answer.contains("ATENDENTE"));
    assert!(!answer.contains("RESERVADO"));
    Ok(())
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn a_client_with_confidencial_cases_only_is_shown_the_way(app: Application) -> laravel::Result<()> {
    let talk = Talk::start(app).await?;
    let none = r#"{"reply":"Você não tem processos.","handover":false,"confidence":"high"}"#;
    let (empty, answer) = talk.asks(1, "Como está meu processo?", none).await;
    assert_eq!(answer, "Você não tem processos.");

    talk.case("RESERVADO-A", "confidencial").await?;
    let (prompt, one) = talk.asks(2, "Como está meu processo?", none).await;
    assert_eq!(prompt, empty, "as for a client without any case");
    assert!(
        !one.contains("não tem processos"),
        "the model was told of no case: {one}"
    );
    assert!(one.contains(NOTE) && one.contains("/portal/entrar") && one.contains("fale com o escritório"));
    assert_eq!(crm_task_count(talk.firm.id).await?, 0);

    talk.case("RESERVADO-B", "confidencial").await?;
    let (_, two) = talk.asks(3, "E o outro?", none).await;
    assert_eq!(one, two, "the text does not say how many");

    // The word that the text offers works whatever the model makes of it.
    let (_, called) = talk.asks(4, " atendente! ", none).await;
    assert!(called.contains("uma pessoa vai responder por aqui"), "{called}");
    assert_eq!(crm_task_count(talk.firm.id).await?, 1);
    Ok(())
}

/// A case that the portal does not show either gives no hint that it exists.
#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn a_case_that_is_not_released_or_in_secrecy_gives_no_hint(app: Application) -> laravel::Result<()> {
    let talk = Talk::start(app).await?;
    let hidden = talk.case("INTERNO", "confidencial").await?;
    laravel::db::query!("UPDATE legal_cases SET portal_enabled = false WHERE id = {hidden.id}")
        .update()
        .await?;
    talk.case("SIGILO", "sigiloso").await?;
    let (prompt, answer) = talk.asks(1, "Como está meu processo?", ANSWER).await;
    assert!(!prompt.contains("INTERNO") && !prompt.contains("SIGILO"));
    assert_eq!(answer, "Seu processo está em andamento.");

    // Without access to the portal, its address is of no use.
    set_level(hidden.id, "confidencial").await?;
    laravel::db::query!("UPDATE legal_cases SET portal_enabled = true WHERE id = {hidden.id}")
        .update()
        .await?;
    laravel::db::query!("UPDATE portal_accesses SET status = 'revogado' WHERE contact_id = {talk.client.id}")
        .update()
        .await?;
    let (prompt, answer) = talk.asks(2, "E agora?", ANSWER).await;
    assert!(!prompt.contains("INTERNO") && !answer.contains(NOTE));
    Ok(())
}

/// Nothing of an earlier answer is kept for the next prompt.
#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn a_case_that_became_confidencial_does_not_come_back(app: Application) -> laravel::Result<()> {
    let talk = Talk::start(app).await?;
    let case = talk.case("MUDOU", "normal").await?;
    let spoken = r#"{"reply":"MUDOU-resumo","handover":false,"confidence":"high"}"#;
    let (prompt, answer) = talk.asks(1, "Como está meu processo?", spoken).await;
    assert!(prompt.contains("MUDOU-titulo") && answer.contains("MUDOU-resumo"));

    set_level(case.id, "confidencial").await?;
    let (prompt, answer) = talk.asks(2, "Repita, por favor", spoken).await;
    assert!(!prompt.contains("MUDOU"), "{prompt}");
    assert!(!answer.contains("MUDOU") && answer.contains(NOTE), "{answer}");
    Ok(())
}

/// Answers with what it was told, after the case has got the new state.
struct SlowModel {
    case_id: i64,
    level: &'static str,
    released: bool,
}

impl LlmProvider for SlowModel {
    fn complete<'a>(&'a self, _request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        Box::pin(async move {
            laravel::db::query!(
                "UPDATE legal_cases SET confidentiality_level = {self.level}, portal_enabled = {self.released}
                 WHERE id = {self.case_id}"
            )
            .update()
            .await
            .unwrap();
            Ok(completion(
                r#"{"reply":"MUDOU-resumo","handover":false,"confidence":"high"}"#,
            ))
        })
    }

    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        FakeLlmProvider.embed(request)
    }
}

#[laravel::test(app = app_with_whatsapp_and_gemini)]
async fn a_case_that_changes_while_the_model_writes_is_not_sent(app: Application) -> laravel::Result<()> {
    let talk = Talk::start(app).await?;
    let case = talk.case("MUDOU", "normal").await?;
    let change = |level, released| {
        Arc::new(SlowModel {
            case_id: case.id,
            level,
            released,
        })
    };
    let answer = talk.asks_model(1, "Como está?", change("confidencial", true)).await;
    assert!(!answer.contains("MUDOU") && answer.contains(NOTE), "{answer}");

    // Withdrawn from the portal too: a person answers.
    set_level(case.id, "normal").await?;
    let answer = talk.asks_model(2, "Como está?", change("normal", false)).await;
    assert!(!answer.contains("MUDOU") && !answer.contains(NOTE), "{answer}");
    assert!(answer.contains("Uma pessoa da nossa equipe vai responder"), "{answer}");
    Ok(())
}
