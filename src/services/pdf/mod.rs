//! Every PDF ActaZ writes comes from here (ADR 0088).
//!
//! The caller gives a title and [`Html`]; the result is an A4 PDF/A-2b file with numbered pages. Rendering is done in
//! this process by `lambda_pdf_rs`, which reads no file and opens no connection. Work is limited: page source size,
//! documents at a time, and time per document.
//!
//! Five limits of engine 0.8.7 shape the markup used here:
//! - no `<thead>`, `position: fixed`, or footer without page numbers: blocks repeated on every page come out upside
//!   down. Use a first `<tr>` with `<th>` cells.
//! - no `text-indent`;
//! - a paragraph with only a `&nbsp;` has no height. Write a blank line as `<p><br></p>`;
//! - a `nowrap` cell runs over the next column and past the page edge. Give a wide table `table-layout: fixed` and
//!   column widths;
//! - a character missing from the font breaks PDF/A, so [`Html::text`] replaces it.

mod html;

pub use html::Html;

use std::time::Duration;

use lambda_pdf_rs::request::{PdfALevel, PdfMetadataInput, RenderRequest};
use tokio::sync::Semaphore;
use tokio::time::timeout;

/// Largest page source accepted. Drafts are at most 512 KiB of text before escaping.
const MAX_HTML: usize = 4 * 1024 * 1024;
const MAX_AT_ONCE: usize = 2;
const MAX_WAIT: Duration = Duration::from_secs(15);
const MAX_RENDER: Duration = Duration::from_secs(30);

/// CSS pixels in a millimetre.
const MM: f32 = 96.0 / 25.4;

const STYLE: &str = "body{font-family:serif;font-size:12pt;line-height:1.5;color:#000}\
    h1{font-size:14pt;line-height:1.3;text-align:center;margin:0 0 18pt}\
    h2{font-size:12pt;margin:14pt 0 4pt}\
    p{margin:0;overflow-wrap:break-word}\
    table{width:100%;border-collapse:collapse}\
    th,td{padding:4pt 4pt 4pt 0;text-align:left;vertical-align:top;border-bottom:1px solid #999;\
    overflow-wrap:break-word}";
const FOOTER: &str = "<div style=\"font-size:9px;width:100%;text-align:center\">Página \
    <span class=\"pageNumber\"></span> de <span class=\"totalPages\"></span></div>";

static RENDERS: Semaphore = Semaphore::const_new(MAX_AT_ONCE);

pub struct Document {
    /// Shown by PDF readers as the window title. It is not printed.
    pub title: String,
    /// Rules added to the shared style.
    pub style: &'static str,
    pub body: Html,
}

/// Renders the document: 422 when it is too large, 503 when the renderer is busy or fails.
pub async fn render(document: Document) -> laravel::Result<Vec<u8>> {
    if document.body.len() > MAX_HTML {
        return Err(laravel::abort_with(
            422,
            "O documento é grande demais para gerar o PDF. Divida o texto em partes menores.",
        ));
    }
    let permit = timeout(MAX_WAIT, RENDERS.acquire())
        .await
        .map_err(|_| unavailable("busy"))?
        .map_err(|_| unavailable("closed"))?;
    // A render that runs out of time keeps its permit until its thread ends, so the limit stays true.
    let work = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        lambda_pdf_rs::render_pdf(&request(document))
    });
    let finished = timeout(MAX_RENDER, work).await.map_err(|_| unavailable("timeout"))?;
    match finished {
        Ok(Ok(bytes)) if bytes.starts_with(b"%PDF-") => Ok(bytes),
        Ok(_) => Err(unavailable("engine error")),
        Err(_) => Err(unavailable("panic")),
    }
}

/// Only the reason is logged: engine messages may quote the document.
fn unavailable(reason: &'static str) -> laravel::Error {
    tracing::error!(reason, "pdf render failed");
    laravel::abort_with(503, "Não foi possível gerar o PDF agora. Tente novamente em instantes.")
}

fn request(document: Document) -> RenderRequest {
    let html = format!(
        "<!doctype html><html lang=\"pt-BR\"><head><style>{STYLE}{}</style></head><body>{}</body></html>",
        document.style,
        document.body.into_string()
    );
    RenderRequest {
        html,
        width_px: 210.0 * MM,
        height_px: 297.0 * MM,
        has_explicit_size: true,
        margin_top_px: 30.0 * MM,
        margin_left_px: 30.0 * MM,
        margin_right_px: 20.0 * MM,
        margin_bottom_px: 20.0 * MM,
        print_background: true,
        display_header_footer: true,
        header_template: "<span></span>".to_string(),
        footer_template: FOOTER.to_string(),
        metadata: Some(PdfMetadataInput {
            title: Some(html::printable(&document.title)),
            creator: Some("ActaZ".to_string()),
            pdfa: Some(PdfALevel::PdfA2b),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Renders the document and reads its text back from the file, one line per printed line.
#[cfg(test)]
pub(crate) async fn printed_text(document: Document) -> String {
    let bytes = render(document).await.unwrap();
    crate::services::rag::extract::extract_text("application/pdf", &bytes).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn text_of(body: Html) -> String {
        let title = "Réplica".to_string();
        printed_text(Document { title, style: "", body }).await
    }

    fn words(text: &str) -> Vec<&str> {
        text.split_whitespace().collect()
    }

    /// Generated drafts are indexed for search from the PDF itself, so every word must come back.
    #[tokio::test]
    async fn text_survives_the_round_trip() {
        let source = "A autora, já qualificada, dá em fiança — “sob confissão” — o ofício nº 12, § 2º: R$ 1.234,56 \
            & <script>alert('x')</script> à Łódź, às 14h30.";
        let mut body = Html::new();
        body.markup("<h1>").text("EXCELENTÍSSIMO JUÍZO").markup("</h1><p>");
        body.text(source).markup("</p>");
        let text = text_of(body).await;
        let expected = format!("EXCELENTÍSSIMO JUÍZO {source} Página 1 de 1");
        assert_eq!(words(&text), words(&expected));
    }

    #[tokio::test]
    async fn long_documents_are_numbered_and_long_words_wrap() {
        let mut body = Html::new();
        for _ in 0..60 {
            body.markup("<p>").text(&"palavra ".repeat(60)).markup("</p>");
        }
        let word = "x".repeat(300);
        body.markup("<p>").text(&word).markup("</p>");
        let text = text_of(body).await;
        assert!(text.contains("Página 2 de "));
        assert_eq!(text.matches("palavra").count(), 60 * 60);
        assert_eq!(text.matches('x').count(), 300);
        assert!(!text.contains(&word), "the word was broken into lines");
    }

    #[tokio::test]
    async fn files_are_marked_pdfa_and_name_no_one() {
        let mut body = Html::new();
        body.markup("<p>").text("Teste").markup("</p>");
        let document = Document {
            title: "Minuta".to_string(),
            style: "",
            body,
        };
        let bytes = render(document).await.unwrap();
        let raw = String::from_utf8_lossy(&bytes);
        assert!(raw.contains("<pdfaid:part>2</pdfaid:part>"));
        assert!(raw.contains("<pdfaid:conformance>B</pdfaid:conformance>"));
        assert!(!raw.contains("/Author"));
    }

    #[tokio::test]
    async fn oversized_documents_are_refused() {
        let mut body = Html::new();
        body.text(&"a".repeat(MAX_HTML + 1));
        let document = Document {
            title: String::new(),
            style: "",
            body,
        };
        assert_eq!(render(document).await.unwrap_err().status(), 422);
    }
}
