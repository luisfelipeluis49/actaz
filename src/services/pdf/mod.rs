//! Every PDF ActaZ writes comes from here (ADR 0088).
//!
//! The caller gives a title and [`Html`]; the result is an A4 PDF/A-2b file with numbered pages, tagged for screen
//! readers. The page is drawn by the `actaz-pdf` Worker (`deploy/cloudflare-pdf`), which runs `@pdfs/blood-pdf` and
//! keeps nothing. [`PdfRenderer`] is the seam: the app uses [`PdfService`], tests inject [`FakePdfRenderer`].
//!
//! What shapes the markup used here (engine 0.2.7, ADR 0088 §9):
//! - it lays out as a browser does, so `body` needs `margin:0`;
//! - it adds cell padding on top of percentage column widths. The shared style sets `box-sizing:border-box`;
//! - the header row of a long table goes in `<thead>`, which repeats on every page;
//! - a table with `border-collapse:collapse` can leave the border of a row behind at the foot of a page. The shared style
//!   separates the borders; a table that collapses them needs `break-inside:avoid`;
//! - `widows` is not kept in a paragraph of three lines. Keep a short paragraph whole with `break-inside:avoid`;
//! - a character missing from the font would be drawn as `?`, and a dingbat stops the render, so [`Html::text`] only
//!   lets through what the font has.

mod fake;
mod html;
mod service;

pub use fake::FakePdfRenderer;
pub use html::Html;
pub use service::PdfService;

use std::future::Future;
use std::pin::Pin;

use serde::Serialize;

/// Largest page source accepted: about 200 pages of text, or 2,000 invoice lines. It bounds the CPU time and memory one
/// document may take in the Worker.
const MAX_HTML: usize = 512 * 1024;

const STYLE: &str = "body{margin:0;font-family:serif;font-size:12pt;line-height:1.5;color:#000;overflow-wrap:break-word}\
    h1{font-size:14pt;line-height:1.3;text-align:center;margin:0 0 18pt}\
    h2{font-size:12pt;margin:14pt 0 4pt;break-after:avoid}\
    p{margin:0}\
    table{width:100%;border-collapse:separate;border-spacing:0}\
    tr{break-inside:avoid}\
    th,td{box-sizing:border-box;padding:4pt 4pt 4pt 0;text-align:left;vertical-align:top;border-bottom:1px solid #999}";
const FOOTER: &str = "<div style=\"font-family:serif;font-size:10px;width:100%;text-align:center\">Página \
    <span class=\"pageNumber\"></span> de <span class=\"totalPages\"></span></div>";

pub struct Document {
    /// Shown by PDF readers as the window title. It is not printed.
    pub title: String,
    /// Rules added to the shared style.
    pub style: &'static str,
    pub body: Html,
}

/// One page source, as the Worker takes it (`deploy/cloudflare-pdf/src/handler.ts`). It has no `Debug`, so the text of a
/// document cannot end up in a log.
#[derive(Clone, Serialize)]
pub struct Page {
    pub title: String,
    pub html: String,
    footer: &'static str,
    margin: Margin,
}

/// Millimetres.
#[derive(Clone, Copy, Serialize)]
struct Margin {
    top: u8,
    right: u8,
    bottom: u8,
    left: u8,
}

pub type PdfFuture<'a> = Pin<Box<dyn Future<Output = laravel::Result<Vec<u8>>> + Send + 'a>>;

/// Draws one page source as a PDF file. Dyn-compatible on purpose: handlers take `Inject<dyn PdfRenderer>`.
pub trait PdfRenderer: Send + Sync {
    fn draw<'a>(&'a self, page: &'a Page) -> PdfFuture<'a>;
}

/// Renders the document: 422 when it is too large, 503 when the service is missing, busy, or fails. It waits for the
/// network, so never call it inside a database transaction.
pub async fn render(renderer: &dyn PdfRenderer, document: Document) -> laravel::Result<Vec<u8>> {
    if document.body.len() > MAX_HTML {
        return Err(too_large());
    }
    let bytes = renderer.draw(&page(document)).await?;
    if !bytes.starts_with(b"%PDF-") {
        return Err(unavailable("not a PDF"));
    }
    Ok(bytes)
}

fn too_large() -> laravel::Error {
    laravel::abort_with(
        422,
        "O documento é grande demais para gerar o PDF. Divida o texto em partes menores.",
    )
}

/// Only the reason is logged: anything else may quote the document.
fn unavailable(reason: &str) -> laravel::Error {
    tracing::error!(reason, "pdf render failed");
    laravel::abort_with(503, "Não foi possível gerar o PDF agora. Tente novamente em instantes.")
}

fn page(document: Document) -> Page {
    Page {
        html: format!(
            "<!doctype html><html lang=\"pt-BR\"><head><style>{STYLE}{}</style></head><body>{}</body></html>",
            document.style,
            document.body.into_string()
        ),
        title: html::printable(&document.title),
        footer: FOOTER,
        margin: Margin {
            top: 30,
            right: 20,
            bottom: 20,
            left: 30,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(body: Html) -> Document {
        Document {
            title: "Réplica\u{202E}".to_string(),
            style: "p{color:red}",
            body,
        }
    }

    #[tokio::test]
    async fn sends_escaped_text_with_the_page_setup() {
        let renderer = FakePdfRenderer::new();
        let mut body = Html::new();
        body.markup("<p>").text("João & <script>").markup("</p>");
        assert!(render(&*renderer, document(body)).await.unwrap().starts_with(b"%PDF-"));

        let sent = serde_json::to_value(&renderer.pages()[0]).unwrap();
        assert_eq!(sent["title"], "Réplica", "invisible characters are dropped");
        let html = sent["html"].as_str().unwrap();
        assert!(html.contains("p{color:red}</style>"));
        assert!(html.ends_with("<body><p>João &amp; &lt;script&gt;</p></body></html>"));
        assert!(
            sent["footer"]
                .as_str()
                .unwrap()
                .contains("Página <span class=\"pageNumber\">")
        );
        assert_eq!(
            sent["margin"],
            serde_json::json!({ "top": 30, "right": 20, "bottom": 20, "left": 30 })
        );
    }

    #[tokio::test]
    async fn oversized_documents_are_refused_before_they_are_sent() {
        let renderer = FakePdfRenderer::new();
        let mut body = Html::new();
        body.text(&"a".repeat(MAX_HTML + 1));
        assert_eq!(render(&*renderer, document(body)).await.unwrap_err().status(), 422);
        assert!(renderer.pages().is_empty());
    }
}
