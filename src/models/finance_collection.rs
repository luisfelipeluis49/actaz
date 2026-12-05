use laravel::model::model;
use laravel::time::{Timestamp, civil::Date};

#[model(table = "finance_title_charges")]
pub struct FinanceTitleCharge {
    pub id: i64,
    pub firm_id: i64,
    pub title_id: i64,
    pub multa_bps: i32,
    pub encargos_mode: String,
    pub contratual_monthly_bps: Option<i32>,
    pub collection_task_created_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "economic_indices")]
pub struct EconomicIndex {
    pub id: i64,
    pub firm_id: i64,
    pub series: String,
    pub month: Date,
    pub rate_ppm: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "collection_reminders")]
pub struct CollectionReminder {
    pub id: i64,
    pub firm_id: i64,
    pub title_id: i64,
    pub offset_days: i16,
    pub channel: String,
    pub timezone: String,
    pub scheduled_at: Timestamp,
    pub active: bool,
    pub created_at: Timestamp,
}

#[model(table = "collection_outbox")]
pub struct CollectionOutbox {
    pub id: i64,
    pub firm_id: i64,
    pub reminder_id: i64,
    pub title_id: i64,
    pub contact_id: i64,
    pub channel: String,
    pub subject: String,
    pub body: String,
    pub status: String,
    pub created_at: Timestamp,
}
