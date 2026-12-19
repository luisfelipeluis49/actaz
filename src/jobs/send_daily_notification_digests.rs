use laravel::queue::{Queueable, job};

use crate::services::notifications::digest;

#[derive(Default, Queueable)]
pub struct SendDailyNotificationDigests;

#[job]
impl SendDailyNotificationDigests {
    pub async fn handle(self) -> laravel::Result<()> {
        digest::send_daily_digests(laravel::now().timestamp()).await?;
        Ok(())
    }
}
