use laravel::db;
use laravel::time::Timestamp;

use crate::models::LegalCase;
use crate::models::notification::DELIVERY_DAILY_DIGEST;
use crate::services::mail_outbox::{self, CATEGORY_NOTIFICATION_DIGEST, NewOutboxMail};
use crate::services::stagnation::sao_paulo_date;
use crate::support::deadlines::format_date_br;

#[derive(db::FromRow)]
struct DigestRecipient {
    firm_id: i64,
    user_id: i64,
    email: String,
}

#[derive(db::FromRow)]
struct DigestItem {
    id: i64,
    legal_case_id: Option<i64>,
    title: String,
    body: String,
    link_url: Option<String>,
}

/// (g) Batches unread, undigested notifications for `daily_digest` users into one pt-BR e-mail via `mail_outbox`.
pub async fn send_daily_digests(now: Timestamp) -> laravel::Result<u64> {
    let today = sao_paulo_date(now)?;
    let recipients = digest_recipients().await?;
    let mut enqueued = 0_u64;
    for recipient in recipients {
        if send_user_digest(&recipient, now, today).await? {
            enqueued += 1;
        }
    }
    Ok(enqueued)
}

async fn digest_recipients() -> laravel::Result<Vec<DigestRecipient>> {
    db::query!(
        "SELECT np.firm_id, np.user_id, u.email
         FROM notification_preferences np
         JOIN firm_user fu ON fu.firm_id = np.firm_id AND fu.user_id = np.user_id
         JOIN users u ON u.id = np.user_id
         WHERE np.delivery_mode = {DELIVERY_DAILY_DIGEST}
           AND fu.active = true
           AND fu.status = 'ativo'
           AND fu.removed_at IS NULL
           AND u.deleted_at IS NULL
         ORDER BY np.firm_id ASC, np.user_id ASC"
    )
    .select_as::<DigestRecipient>()
    .await
}

async fn send_user_digest(
    recipient: &DigestRecipient,
    now: Timestamp,
    today: laravel::time::civil::Date,
) -> laravel::Result<bool> {
    db::transaction(async |tx| {
        let claimed = claim_undigested_items(tx, recipient.firm_id, recipient.user_id).await?;
        let items = filter_visible_items(recipient.firm_id, recipient.user_id, claimed).await?;
        if items.is_empty() {
            return Ok(false);
        }
        let ids: Vec<i64> = items.iter().map(|i| i.id).collect();
        let (subject, body) = format_digest(&items, today);
        let dedupe_key = format!("digest:{}:{}:{today}", recipient.firm_id, recipient.user_id);

        let enqueued = mail_outbox::enqueue_in_tx(
            tx,
            NewOutboxMail {
                firm_id: recipient.firm_id,
                recipient_user_id: Some(recipient.user_id),
                recipient_email: recipient.email.clone(),
                subject,
                text_body: body,
                category: CATEGORY_NOTIFICATION_DIGEST.to_string(),
                dedupe_key: Some(dedupe_key),
            },
        )
        .await?;
        if enqueued.is_none() {
            return Ok(false);
        }
        mark_digested(tx, recipient.firm_id, recipient.user_id, now, ids).await?;
        Ok(true)
    })
    .await
}

async fn claim_undigested_items(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    user_id: i64,
) -> laravel::Result<Vec<DigestItem>> {
    tx.query(
        "SELECT id, legal_case_id, title, body, link_url
         FROM in_app_notifications
         WHERE firm_id = $1 AND user_id = $2
           AND read_at IS NULL AND digest_sent_at IS NULL
         ORDER BY created_at ASC, id ASC
         FOR UPDATE SKIP LOCKED",
    )
    .bind(firm_id)
    .bind(user_id)
    .select_as::<DigestItem>()
    .await
}

async fn filter_visible_items(firm_id: i64, user_id: i64, items: Vec<DigestItem>) -> laravel::Result<Vec<DigestItem>> {
    let mut visible = Vec::with_capacity(items.len());
    for item in items {
        if LegalCase::can_view_id(user_id, firm_id, item.legal_case_id).await? {
            visible.push(item);
        }
    }
    Ok(visible)
}

async fn mark_digested(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    now: Timestamp,
    ids: Vec<i64>,
) -> laravel::Result<()> {
    for id in ids {
        tx.query(
            "UPDATE in_app_notifications
             SET digest_sent_at = $1
             WHERE firm_id = $2 AND user_id = $3 AND id = $4",
        )
        .bind(now)
        .bind(firm_id)
        .bind(user_id)
        .bind(id)
        .update()
        .await?;
    }
    Ok(())
}

fn format_digest(items: &[DigestItem], today: laravel::time::civil::Date) -> (String, String) {
    let date_br = format_date_br(today);
    let subject = format!("[ActaZ] Resumo diário de notificações — {date_br} ({})", items.len());
    let mut lines = vec![format!(
        "Você tem {} notificação(ões) não lida(s) no ActaZ em {date_br}:\n",
        items.len()
    )];
    for item in items.iter().take(50) {
        lines.push(format!("- {}", item.title));
        lines.push(format!("  {}", item.body));
        if let Some(link) = &item.link_url {
            lines.push(format!("  Link: {link}"));
        }
    }
    if items.len() > 50 {
        lines.push(format!(
            "\n... e mais {} notificação(ões). Acesse /erp/notificacoes para ver todas.",
            items.len() - 50
        ));
    }
    (subject, lines.join("\n"))
}
