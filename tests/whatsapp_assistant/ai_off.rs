//! With the AI off, a message gets one neutral answer per conversation window, the conversation waits for a person and
//! the people who handle the inbox are told (#519).

use app::models::{Firm, User, WhatsappThread};
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClientOverride, retention};
use laravel::model::create;
use laravel::testing::prelude::*;
use std::sync::Arc;

use super::{
    app_with_whatsapp, connect_whatsapp, crm_task_count, deliver_webhook, seed_user_with_permission, webhook_payload,
};

const HOUR: i64 = 60 * 60;
const PHONE: &str = "5511955554444";

struct Inbox {
    firm_id: i64,
    admin: User,
    client: Arc<FakeWhatsappClient>,
}

async fn open_inbox(app: &Application) -> laravel::Result<Inbox> {
    let client = Arc::new(FakeWhatsappClient::new("verify-secret"));
    app.swap(WhatsappClientOverride(Some(client.clone())));
    let firm = create!(Firm::factory() {}).await?;
    let admin = seed_user_with_permission(firm.id, "Administrator", Some("whatsapp.gerir")).await?;
    seed_user_with_permission(firm.id, "Collaborator", None).await?;
    connect_whatsapp(firm.id, "waba-off", "pn-off", "tok", "verify-secret").await?;
    Ok(Inbox {
        firm_id: firm.id,
        admin,
        client,
    })
}

impl Inbox {
    async fn receive(&self, app: &Application, wamid: &str, body: &str, timestamp: i64) {
        deliver_webhook(app, webhook_payload("pn-off", wamid, PHONE, body, timestamp)).await;
    }

    fn sent(&self) -> Vec<String> {
        let sent = self.client.sent.lock().unwrap();
        sent.iter().map(|message| message.body.clone()).collect()
    }

    async fn thread(&self) -> laravel::Result<WhatsappThread> {
        WhatsappThread::query()
            .filter(WhatsappThread::firm_id.eq(self.firm_id))
            .first_or_fail()
            .await
    }

    /// Who was told, one entry per notice.
    async fn notified(&self) -> laravel::Result<Vec<(i64,)>> {
        laravel::db::query!(
            "SELECT user_id FROM in_app_notifications
             WHERE firm_id = {self.firm_id} AND kind = 'whatsapp_waiting' ORDER BY id"
        )
        .select_as::<(i64,)>()
        .await
    }

    async fn notice_text(&self) -> laravel::Result<String> {
        let rows = laravel::db::query!(
            "SELECT title || ' ' || COALESCE(body, '') FROM in_app_notifications WHERE firm_id = {self.firm_id}"
        )
        .select_as::<(String,)>()
        .await?;
        Ok(rows.into_iter().map(|(text,)| text).collect())
    }
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

#[laravel::test(app = app_with_whatsapp)]
async fn one_neutral_answer_marks_the_conversation_and_tells_the_inbox(app: Application) -> laravel::Result<()> {
    let inbox = open_inbox(&app).await?;
    inbox
        .receive(&app, "wamid.off1", "Quero falar com um atendente", now())
        .await;
    inbox.receive(&app, "wamid.off2", "Alguém?", now() + 1).await;

    let sent = inbox.sent();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].contains("Uma pessoa da nossa equipe vai responder"), "{sent:?}");
    assert!(!sent[0].contains("indisponível"), "{sent:?}");
    assert!(inbox.thread().await?.needs_human_attention);
    assert_eq!(inbox.notified().await?, vec![(inbox.admin.id,)]);
    let notice = inbox.notice_text().await?;
    for private in ["Maria", "atendente", "5555"] {
        assert!(!notice.contains(private), "{private} in {notice}");
    }
    assert_eq!(crm_task_count(inbox.firm_id).await?, 0);
    Ok(())
}

#[laravel::test(app = app_with_whatsapp)]
async fn a_new_window_gets_a_new_answer(app: Application) -> laravel::Result<()> {
    let inbox = open_inbox(&app).await?;
    // The first window closes one hour from now; the second message arrives after that.
    inbox.receive(&app, "wamid.win1", "Olá", now() - 23 * HOUR).await;
    inbox.receive(&app, "wamid.win2", "Olá de novo", now() + 2 * HOUR).await;

    assert_eq!(inbox.sent().len(), 2);
    assert_eq!(inbox.notified().await?.len(), 1, "the conversation still waits");
    Ok(())
}

#[laravel::test(app = app_with_whatsapp)]
async fn after_a_staff_reply_the_window_is_answered_and_the_inbox_is_told_again(
    app: Application,
) -> laravel::Result<()> {
    let inbox = open_inbox(&app).await?;
    inbox.receive(&app, "wamid.st1", "Olá", now()).await;
    let thread = inbox.thread().await?;
    let client = inbox.client.clone() as Arc<dyn app::services::whatsapp::WhatsappClient>;
    retention::send_manual_reply(inbox.firm_id, thread.id, inbox.admin.id, "Bom dia!", &client).await?;
    assert!(!inbox.thread().await?.needs_human_attention);

    inbox.receive(&app, "wamid.st2", "Obrigada", now() + 1).await;

    assert_eq!(inbox.sent().len(), 2, "the automatic answer and the staff reply");
    assert!(inbox.thread().await?.needs_human_attention);
    assert_eq!(inbox.notified().await?.len(), 2);
    Ok(())
}

#[laravel::test(app = app_with_whatsapp)]
async fn an_opt_out_gets_only_its_confirmation(app: Application) -> laravel::Result<()> {
    let inbox = open_inbox(&app).await?;
    inbox.receive(&app, "wamid.out1", "SAIR", now()).await;
    inbox.receive(&app, "wamid.out2", "Oi", now() + 1).await;

    let sent = inbox.sent();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].contains("não receber mais mensagens"), "{sent:?}");
    assert!(inbox.thread().await?.needs_human_attention);
    Ok(())
}
