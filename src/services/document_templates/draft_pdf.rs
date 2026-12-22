//! Page layout of a generated draft (ADR 0066, ADR 0088).

use crate::services::pdf::{Document, Html};

const STYLE: &str = "p{text-align:justify}";

/// The title, then one paragraph per line of the text. An empty line stays as a blank line.
pub fn document(title: &str, text: &str) -> Document {
    let mut body = Html::new();
    body.markup("<h1>").text(title).markup("</h1>");
    for line in text.split('\n') {
        if line.trim().is_empty() {
            body.markup("<p><br></p>");
        } else {
            body.markup("<p>").text(line).markup("</p>");
        }
    }
    Document {
        title: title.to_string(),
        style: STYLE,
        body,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_paragraphs_and_shows_user_text_as_typed() {
        let draft = document(
            "Procuração",
            "Outorgante: <b>João & Cia</b>\n\nPoderes:\r\n  a) confessar;",
        );
        assert_eq!(draft.title, "Procuração");
        assert_eq!(
            draft.body.as_str(),
            "<h1>Procuração</h1><p>Outorgante: &lt;b&gt;João &amp; Cia&lt;/b&gt;</p><p><br></p>\
             <p>Poderes: </p><p>  a) confessar;</p>"
        );
    }
}
