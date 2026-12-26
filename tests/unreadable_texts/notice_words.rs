//! Somebody types exactly the words of the notice (#519): the field asks for others, and nothing is saved.

use super::*;

const ASKED_FOR_OTHERS: &str = "Estas palavras são o aviso de um texto ilegível. Digite outro texto.";

async fn contacts(firm_id: i64) -> laravel::Result<u64> {
    Contact::query().filter(Contact::firm_id.eq(firm_id)).count().await
}

#[laravel::test]
async fn the_forms_of_the_website_ask_for_other_words(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let before = contacts(firm.id).await?;
    let person = json!({
        "first_name": "Joana", "last_name": "Silva", "name": "Joana Silva", "email": "joana@example.test",
        "phone": "11912345678", "area": "direito-do-trabalho", "date": "2027-01-15", "time": "10:00",
        "subject": "Contato", "description": "Gostaria de conversar.", "privacy_acknowledged": true,
    });
    let fields = [
        ("/contato", "message"),
        ("/agendamento", "message"),
        ("/chatbot/leads", "subject"),
        ("/chatbot/leads", "description"),
    ];
    for (path, field) in fields {
        let mut form = person.clone();
        form[field] = json!(format!(" {PLACEHOLDER} "));
        app.post(path)
            .json(form)
            .await
            .assert_invalid_messages(&[(field, ASKED_FOR_OTHERS)]);
    }
    assert_eq!(contacts(firm.id).await?, before);
    Ok(())
}

#[laravel::test]
async fn the_forms_of_the_office_ask_for_other_words(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    for field in ["subject", "description"] {
        let mut form = json!({ "name": "Pessoa do Aviso" });
        form[field] = json!(PLACEHOLDER);
        app.post("/erp/crm/contacts")
            .acting_as(&office.admin)
            .json(form)
            .await
            .assert_invalid_messages(&[(field, ASKED_FOR_OTHERS)]);
    }
    let contact = create!(Contact::factory() {
        firm_id: office.firm.id,
        name: "Pessoa do Registro",
    })
    .await?;
    app.post(format!("/erp/crm/contacts/{}/interactions", contact.id))
        .acting_as(&office.admin)
        .json(json!({
            "kind": "nota", "direction": "interna", "occurred_at": "2026-12-01T10:00", "summary": PLACEHOLDER,
        }))
        .await
        .assert_invalid_messages(&[("summary", ASKED_FOR_OTHERS)]);
    Ok(())
}
