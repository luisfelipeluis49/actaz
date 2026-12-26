//! Texts for the AI that no key opens (#519): a damaged one is left out and nothing stands in its place.

use app::services::agents::DEFAULT_EMBEDDING_DIMENSIONS as DIMS;
use app::services::agents::FakeLlmProvider;
use app::services::rag;

use super::*;
use crate::common::encrypted::{PLACEHOLDER, lose};

const MODEL: &str = "fake-embedding-v1";

#[laravel::test(app = app_with_ai_enabled)]
async fn a_lost_memory_is_not_indexed_and_the_next_one_is(_: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let text = ("Honorários", "Regra legível do escritório");
    let damaged = seed_approved_memory(f.firm_a.id, f.admin_a.id, None, "firm", text).await?;
    let healthy = seed_approved_memory(f.firm_a.id, f.admin_a.id, None, "firm", text).await?;
    lose("firm_memories", "content_encrypted", damaged.id).await?;
    for memory in [damaged.id, healthy.id] {
        rag::index_firm_memory(f.firm_a.id, memory, &FakeLlmProvider, MODEL, DIMS).await?;
    }
    assert_eq!(firm_memory_chunk_count(f.firm_a.id, damaged.id).await?, 0);
    assert_eq!(firm_memory_chunk_count(f.firm_a.id, healthy.id).await?, 1);

    let hits = rag::search_lexical(&f.admin_a, f.firm_a.id, "regra escritório", Default::default()).await?;
    assert_eq!(hits.len(), 1);
    assert!(hits.iter().all(|hit| !hit.snippet.contains(PLACEHOLDER)));
    Ok(())
}
