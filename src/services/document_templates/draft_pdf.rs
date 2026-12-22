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
    use crate::services::pdf::printed_text;

    #[tokio::test]
    async fn keeps_paragraphs_and_shows_user_text_as_typed() {
        let text = "Outorgante: <b>João & Cia</b>\n\nPoderes:\r\n  a) confessar;";
        let printed = printed_text(document("Procuração", text)).await;
        let lines: Vec<&str> = printed.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
        assert_eq!(
            lines,
            [
                "Procuração",
                "Outorgante: <b>João & Cia</b>",
                "Poderes:",
                "a) confessar;",
                "Página 1 de 1"
            ]
        );
    }

    /// 60 blank lines do not fit on one page with the text around them.
    #[tokio::test]
    async fn blank_lines_take_their_space() {
        let printed = printed_text(document("Procuração", &format!("Início{}Fim", "\n".repeat(61)))).await;
        assert!(printed.contains("Página 2 de 2"), "{printed}");
    }
}
