use laravel::queue::{Queueable, job};

use crate::services::mail_outbox;

const DEFAULT_BATCH_SIZE: i64 = 50;

#[derive(Queueable)]
pub struct DeliverMailOutbox {
    pub limit: i64,
}

impl Default for DeliverMailOutbox {
    fn default() -> Self {
        Self {
            limit: DEFAULT_BATCH_SIZE,
        }
    }
}

#[job(name = "app::jobs::deliver_mail_outbox::DeliverMailOutbox")]
impl DeliverMailOutbox {
    pub async fn handle(self) -> laravel::Result<()> {
        mail_outbox::deliver_batch(self.limit.clamp(1, 200)).await?;
        Ok(())
    }
}
