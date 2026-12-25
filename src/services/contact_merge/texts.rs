//! The triage texts of two contacts that become one.

use crate::models::Contact;

use super::target_error;

/// One text of each kind survives the merge. When the other one cannot be read, nobody can tell what would be lost, and
/// a key found later may still open it (#519). A text that moves into an empty field keeps its bytes.
pub(super) fn ensure_no_text_is_lost(source: &Contact, target: &Contact) -> laravel::Result<()> {
    let pairs = [
        ("assunto", &source.subject, &target.subject),
        ("descrição", &source.description, &target.description),
    ];
    for (field, moved, kept) in pairs {
        if moved.is_none() || kept.is_none() {
            continue;
        }
        let damaged = [(source, moved), (target, kept)];
        if let Some((contact, _)) = damaged.into_iter().find(|(_, text)| text.is_unreadable()) {
            return Err(target_error(&format!(
                "O campo {field} do contato {} está ilegível, e a mesclagem apagaria um dos dois textos. Peça a quem faz \
                 a triagem desse contato que o digite de novo em “Editar triagem”, ou ao suporte que o apague, e mescle \
                 outra vez.",
                contact.name
            )));
        }
    }
    Ok(())
}
