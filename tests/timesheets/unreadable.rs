//! One hour whose text no key opens (#519): the week and the approvals stay, and a save keeps the stored bytes.

use super::*;
use crate::common::encrypted::{PLACEHOLDER, assert_opens, lose, stored};

async fn hour(f: &Fixture, text: &str, status: &str) -> laravel::Result<i64> {
    let author = member(f.firm.id, f.admin.id).await?;
    direct_entry(f.firm.id, author, f.legal_case.id, DAY, 30, text, status, None, None).await
}

#[laravel::test]
async fn the_week_and_the_approvals_keep_the_lost_hour(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    for status in ["rascunho", "enviado"] {
        hour(&f, "Hora legível", status).await?;
        lose("time_entries", "description", hour(&f, "Hora perdida", status).await?).await?;
    }
    assert_opens(&app, &f.admin, &format!("/erp/horas?semana={DAY}"), "Hora legível").await;
    assert_opens(&app, &f.admin, "/erp/horas/aprovacoes", "Hora legível").await;
    Ok(())
}

#[laravel::test]
async fn a_save_without_a_new_text_keeps_the_lost_one(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    let id = hour(&f, "Hora perdida", "rascunho").await?;
    let kept = lose("time_entries", "description", id).await?;
    let save = async |text: &str| {
        app.put(format!("/erp/horas/{id}"))
            .acting_as(&f.admin)
            .header("accept", "application/json")
            .json(time_entry(f.legal_case.id, DAY, "45", text))
            .await
    };
    save("").await.assert_redirect();
    assert_eq!(stored("time_entries", "description", id).await?, Some(kept));
    let minutes = query!("SELECT minutes FROM time_entries WHERE id = {id}")
        .scalar::<i32>()
        .await?;
    assert_eq!(minutes, Some(45), "the rest of the form is saved");
    save(PLACEHOLDER).await.assert_status(422);
    save("Reunião com o cliente").await.assert_redirect();
    let text = stored("time_entries", "description", id).await?.expect("text");
    assert_eq!(laravel::crypt::decrypt_string(&text)?, "Reunião com o cliente");
    save("").await.assert_status(422);
    Ok(())
}
