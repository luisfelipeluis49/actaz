use laravel::prelude::*;
use serde_json::{Value, json};

use crate::services::payments;

pub async fn asaas(Params(public_id): Params<String>, request: Request) -> laravel::Result<Json<Value>> {
    let Some(token) = request.header("asaas-access-token") else {
        return Err(laravel::abort(401));
    };
    let connection = payments::authenticate_webhook(&public_id, token).await?;
    let payload: Value = request.parse()?;
    payments::receive_webhook(&connection, payload).await?;
    Ok(Json(json!({"received": true})))
}
