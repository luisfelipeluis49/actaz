//! Page layout of a generated draft (ADR 0066, ADR 0088).

use crate::services::pdf::{Document, Html};

const STYLE: &str = "p{text-align:justify;break-inside:avoid}.long{break-inside:auto}";

/// A paragraph of more characters than this fills four lines or more, so it may go on to the next page. A shorter one is
/// kept whole: of three lines the engine would leave one alone on the next page.
const LONG: usize = 270;

/// The title, then one paragraph per line of the text. An empty line stays as a blank line.
pub fn document(title: &str, text: &str) -> Document {
    let mut body = Html::new();
    body.markup("<h1>").text(title).markup("</h1>");
    for line in text.split('\n') {
        if line.trim().is_empty() {
            body.markup("<p><br></p>");
        } else {
            let long = line.chars().count() > LONG;
            body.markup(if long { "<p class=\"long\">" } else { "<p>" })
                .text(line)
                .markup("</p>");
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

    #[test]
    fn only_a_long_paragraph_may_go_on_to_the_next_page() {
        let (short, long) = ("á".repeat(LONG), "á".repeat(LONG + 1));
        let body = document("t", &format!("{short}\n{long}")).body;
        assert!(
            body.as_str()
                .ends_with(&format!("<p>{short}</p><p class=\"long\">{long}</p>"))
        );
    }
}
