//! The PDF Worker's stand-in: no test reaches the network.

use std::sync::Arc;

use app::services::pdf::{FakePdfRenderer, PdfRenderer};
use laravel::testing::prelude::*;

/// Makes the app draw PDFs with a fake that keeps every page it receives.
pub fn fake_renderer(app: &Application) -> Arc<FakePdfRenderer> {
    let renderer = FakePdfRenderer::new();
    app.swap_as(Arc::clone(&renderer) as Arc<dyn PdfRenderer>);
    renderer
}
