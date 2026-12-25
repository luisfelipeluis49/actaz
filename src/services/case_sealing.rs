//! What follows a case when it is sealed or unsealed (#28, ADR 0014), besides its own text and its publications, which
//! `LegalCase::write_text` keeps in step itself.

use crate::services::{
    agent_runtime, case_act_explanations, court_filing, document_validation, filing_proofs, invoicing, portal, rag,
};

const PLACEHOLDER: &str = "[sigiloso]";

/// Runs inside the transaction that writes the case. The first error stops it, and the case stays as it was.
pub async fn follow(firm_id: i64, case_id: i64, sealed: bool) -> laravel::Result<()> {
    // Filing proofs of its deadlines (#29, ADR 0015).
    Box::pin(filing_proofs::reseal_for_case(firm_id, case_id, sealed)).await?;
    // Assisted court-filing packages and attachments (#212, ADR 0079).
    Box::pin(court_filing::reseal_for_case(firm_id, case_id, sealed)).await?;
    if sealed {
        Box::pin(invoicing::hide_sealed_case(firm_id, case_id)).await?;
        Box::pin(rag::purge_case(firm_id, case_id)).await?;
        Box::pin(agent_runtime::scrub_runs_for_case(firm_id, case_id, PLACEHOLDER)).await?;
        Box::pin(document_validation::scrub_for_case(firm_id, case_id, PLACEHOLDER)).await?;
        // The explanations first, as in an approval, so none publishes a summary in between.
        Box::pin(case_act_explanations::revoke_for_sealed_case(firm_id, case_id)).await?;
        Box::pin(portal::disable_for_sealed_case(firm_id, case_id)).await?;
    }
    Ok(())
}
