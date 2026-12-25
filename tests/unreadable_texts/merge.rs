//! Merging deletes one contact, so it may not take the only text that still can be read, or that a key may open again.

use laravel::testing::TestResponse;

use super::*;

type Texts = (Option<String>, Option<String>);

fn readable(text: &str) -> laravel::Result<Option<String>> {
    Ok(Some(laravel::crypt::encrypt_string(text)?))
}

async fn contact(office: &Office, name: &str, texts: &Texts) -> laravel::Result<Contact> {
    let contact = create!(Contact::factory() { firm_id: office.firm.id, name: name }).await?;
    let (subject, description) = texts;
    db::query!("UPDATE contacts SET subject = {subject}, description = {description} WHERE id = {contact.id}")
        .update()
        .await?;
    Ok(contact)
}

/// `None` when the contact is gone.
async fn stored(contact: &Contact) -> laravel::Result<Option<Texts>> {
    db::query!("SELECT subject, description FROM contacts WHERE id = {contact.id}")
        .select_one_as::<Texts>()
        .await
}

async fn merge(app: &Application, office: &Office, source: &Contact, target: &Contact) -> TestResponse {
    app.post(format!("/erp/crm/contatos/{}/mesclar", source.id))
        .acting_as(&office.admin)
        .json(json!({ "target_contact_id": target.id }))
        .await
}

#[laravel::test]
async fn two_texts_are_not_merged_while_one_is_unreadable(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let lost = Some(lost()?);
    let cases: [(Texts, Texts, &str); 4] = [
        (
            (readable("Relato")?, None),
            (lost.clone(), None),
            "assunto do contato Fica",
        ),
        (
            (lost.clone(), None),
            (readable("Relato")?, None),
            "assunto do contato Sai",
        ),
        (
            (None, readable("Relato")?),
            (None, lost.clone()),
            "descrição do contato Fica",
        ),
        (
            (None, lost.clone()),
            (None, readable("Relato")?),
            "descrição do contato Sai",
        ),
    ];
    for (of_source, of_target, named) in cases {
        let source = contact(&office, "Sai", &of_source).await?;
        let target = contact(&office, "Fica", &of_target).await?;
        let refused = merge(&app, &office, &source, &target).await;
        refused.assert_invalid(&["target_contact_id"]).assert_see(named);
        assert_eq!(stored(&source).await?, Some(of_source), "{named}");
        assert_eq!(stored(&target).await?, Some(of_target), "{named}");
    }
    Ok(())
}

#[laravel::test]
async fn an_unreadable_text_moves_into_an_empty_field_as_it_is(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let of_source = (Some(lost()?), Some(lost()?));
    let source = contact(&office, "Sai", &of_source).await?;
    let target = contact(&office, "Fica", &(None, None)).await?;
    merge(&app, &office, &source, &target).await.assert_redirect();
    assert_eq!(stored(&source).await?, None);
    assert_eq!(stored(&target).await?, Some(of_source));
    Ok(())
}

#[laravel::test]
async fn of_two_readable_texts_the_target_keeps_its_own(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let of_target = (readable("Assunto que fica")?, None);
    let of_source = (readable("Assunto que sai")?, readable("Descrição que passa")?);
    let source = contact(&office, "Sai", &of_source).await?;
    let target = contact(&office, "Fica", &of_target).await?;
    merge(&app, &office, &source, &target).await.assert_redirect();
    assert_eq!(stored(&source).await?, None);
    assert_eq!(stored(&target).await?, Some((of_target.0, of_source.1)));
    Ok(())
}
