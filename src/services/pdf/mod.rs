//! Every PDF ActaZ writes comes from here (ADR 0088).
//!
//! The caller gives a title and [`Html`]; the result is an A4 PDF/A-2b file with numbered pages. The page is drawn by
//! the `actaz-pdf` Worker (`deploy/cloudflare-pdf`), which runs `@pdfs/lambda-pdf` and keeps nothing. [`PdfRenderer`]
//! is the seam: the app uses [`PdfService`], tests inject [`FakePdfRenderer`].
//!
//! Five limits of engine 0.8.7 shape the markup used here (lambda-pdf#16 to #20):
//! - no `<thead>`, `position: fixed`, or footer without page numbers: blocks repeated on every page come out upside
//!   down. Use a first `<tr>` with `<th>` cells.
//! - no `text-indent`;
//! - a paragraph with only a `&nbsp;` has no height. Write a blank line as `<p><br></p>`;
//! - a `nowrap` cell runs over the next column and past the page edge. Give a wide table `table-layout: fixed` and
//!   column widths;
//! - a character missing from the font breaks PDF/A, so [`Html::text`] replaces it.

mod fake;
mod html;
mod service;

pub use fake::FakePdfRenderer;
pub use html::Html;
pub use service::PdfService;

use std::future::Future;
use std::pin::Pin;

use serde::Serialize;

/// Largest page source accepted: about 200 pages of text, or 2,000 invoice lines. The engine needs 140 to 270 bytes of
/// memory per character, and a Worker has 128 MB (lambda-pdf#22).
const MAX_HTML: usize = 512 * 1024;

const STYLE: &str = "body{font-family:serif;font-size:12pt;line-height:1.5;color:#000}\
    h1{font-size:14pt;line-height:1.3;text-align:center;margin:0 0 18pt}\
    h2{font-size:12pt;margin:14pt 0 4pt}\
    p{margin:0;overflow-wrap:break-word}\
    table{width:100%;border-collapse:collapse}\
    th,td{padding:4pt 4pt 4pt 0;text-align:left;vertical-align:top;border-bottom:1px solid #999;\
    overflow-wrap:break-word}";
const FOOTER: &str = "<div style=\"font-size:9px;width:100%;text-align:center\">Página \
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
