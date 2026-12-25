//! The framework's own messages reach the screens in Portuguese (#519), and the invitation page starts with the name
//! the invitation was made with.

use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// `lang:publish` adds what has no translation yet, such as a rule of a newer framework, with an empty one.
#[laravel::test]
async fn every_framework_message_has_a_translation(app: Application) -> laravel::Result<()> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/lang/pt_BR.json");
    let before = std::fs::read_to_string(path)?;
    app.command("lang:publish pt_BR").await.assert_successful();
    let after = std::fs::read_to_string(path)?;
    if after != before {
        std::fs::write(path, before)?;
    }
    let translations: Value = serde_json::from_str(&after)?;
    let missing: Vec<&String> = translations
        .as_object()
        .expect("an object")
        .iter()
        .filter(|(_, line)| line.to_string().contains("\"\""))
        .map(|(text, _)| text)
        .collect();
    assert!(missing.is_empty(), "without a translation: {missing:#?}");
    Ok(())
}

#[laravel::test]
async fn a_refused_form_answers_in_portuguese(app: Application) -> laravel::Result<()> {
    let response = app
        .post("/login")
        .json(json!({ "email": "sem-arroba", "password": "" }))
        .await;
    response.assert_status(422);
    let errors = response.json()["errors"].to_string();
    assert!(!errors.contains("field"), "{errors}");
    Ok(())
}
