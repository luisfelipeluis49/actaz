use std::str::FromStr;

use laravel::db::{self, FromRow};
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::json;

#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct IndexRate {
    pub series: String,
    pub month: Date,
    pub rate_ppm: i64,
}

#[derive(FromRow, Serialize)]
pub struct EconomicIndexRow {
    pub id: i64,
    pub series: String,
    pub month: String,
    pub rate_ppm: String,
}

pub async fn indices(firm_id: i64) -> laravel::Result<Vec<EconomicIndexRow>> {
    db::query!("SELECT id,series,month::text AS month,rate_ppm::text AS rate_ppm FROM economic_indices WHERE firm_id={firm_id} ORDER BY month DESC,series,id DESC")
        .select_as::<EconomicIndexRow>().await
}

pub async fn save_index(
    firm_id: i64,
    index_id: Option<i64>,
    series: &str,
    month: &str,
    rate_ppm: i64,
    user_id: i64,
) -> laravel::Result<i64> {
    let month_date = Date::from_str(month).map_err(|_| laravel::abort(404))?;
    if !matches!(series, "ipca" | "taxa_legal") || month_date.day() != 1 {
        return Err(laravel::validation::InvalidInput::new().into());
    }
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        let id = if let Some(index_id) = index_id {
            tx.query("UPDATE economic_indices SET series=$1,month=$2,rate_ppm=$3,updated_at=now() WHERE firm_id=$4 AND id=$5 RETURNING id")
                .bind(series).bind(month_date).bind(rate_ppm).bind(firm_id).bind(index_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(404))?
        } else {
            tx.query("INSERT INTO economic_indices(firm_id,series,month,rate_ppm) VALUES($1,$2,$3,$4)
                ON CONFLICT(firm_id,series,month) DO UPDATE SET rate_ppm=EXCLUDED.rate_ppm,updated_at=now() RETURNING id")
                .bind(firm_id).bind(series).bind(month_date).bind(rate_ppm).scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?
        };
        tx.query("INSERT INTO activity_log(firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES($1,$2,'finance.economic_index.saved','EconomicIndex',$3,$4,now())")
            .bind(firm_id).bind(user_id).bind(id).bind(json!({"kind":series})).insert().await?;
        Ok(id)
    }).await
}

pub async fn title_indices(firm_id: i64, due_on: Date, through: Date) -> laravel::Result<Vec<IndexRate>> {
    let first = Date::new(due_on.year(), due_on.month(), 1).map_err(|_| laravel::abort(500))?;
    let last = Date::new(through.year(), through.month(), 1).map_err(|_| laravel::abort(500))?;
    db::query!("SELECT series,month,rate_ppm FROM economic_indices WHERE firm_id={firm_id} AND month BETWEEN {first} AND {last}")
        .select_as::<IndexRate>().await
}
