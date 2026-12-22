//! The renderer for tests: it touches no network and keeps what it was asked to draw.

use std::sync::{Arc, Mutex};

use super::{Page, PdfFuture, PdfRenderer};

/// A real one-page file made by the Worker from invented text. `rag::pdf_text` tests read it back.
const SAMPLE: &[u8] = include_bytes!("sample.pdf");

#[derive(Default)]
pub struct FakePdfRenderer(Mutex<Vec<Page>>);

impl FakePdfRenderer {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn pages(&self) -> Vec<Page> {
        self.0.lock().expect("fake pdf pages").clone()
    }
}

impl PdfRenderer for FakePdfRenderer {
    fn draw<'a>(&'a self, page: &'a Page) -> PdfFuture<'a> {
        self.0.lock().expect("fake pdf pages").push(page.clone());
        Box::pin(async { Ok(SAMPLE.to_vec()) })
    }
}
