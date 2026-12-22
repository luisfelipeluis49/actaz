//! The PDF Worker's stand-in: no test reaches the network.

use std::sync::Arc;

use app::services::pdf::{FakePdfRenderer, Page, PdfFuture, PdfRenderer};
use laravel::db;
use laravel::testing::prelude::*;

/// Makes the app draw PDFs with a fake that keeps every page it receives.
pub fn fake_renderer(app: &Application) -> Arc<FakePdfRenderer> {
    let renderer = FakePdfRenderer::new();
    app.swap_as(Arc::clone(&renderer) as Arc<dyn PdfRenderer>);
    renderer
}

/// Runs `sql` on the row `id` while the page is being drawn, as another person could.
struct ChangingRenderer {
    sql: &'static str,
    id: i64,
    inner: Arc<FakePdfRenderer>,
}

impl PdfRenderer for ChangingRenderer {
    fn draw<'a>(&'a self, page: &'a Page) -> PdfFuture<'a> {
        Box::pin(async {
            db::transaction(async |tx| tx.query(self.sql).bind(self.id).update().await).await?;
            self.inner.draw(page).await
        })
    }
}

/// Makes the app draw PDFs with a fake that first changes the row `id`.
pub fn change_while_drawing(app: &Application, sql: &'static str, id: i64) {
    let inner = FakePdfRenderer::new();
    app.swap_as(Arc::new(ChangingRenderer { sql, id, inner }) as Arc<dyn PdfRenderer>);
}
