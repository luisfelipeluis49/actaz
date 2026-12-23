use laravel::queue::{Queueable, job};

use crate::services::notifications::digest;

#[derive(Default, Queueable)]
pub struct SendDailyNotificationDigests;

#[job(name = "app::jobs::send_daily_notification_digests::SendDailyNotificationDigests")]
impl SendDailyNotificationDigests {
    pub async fn handle(self) -> laravel::Result<()> {
        digest::send_daily_digests(laravel::now().timestamp()).await?;
        Ok(())
    }
}
