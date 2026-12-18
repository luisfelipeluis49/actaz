//! Deadline work workflow (#29): state machine over HTTP, segregation of duties, mandatory filing proof, private
//! downloads, sealed-case encryption, permissions and tenant isolation. The full status × action table is unit
//! tested in `src/models/deadline_workflow.rs`.

mod filing_proofs;
mod permissions_and_isolation;
mod state_machine;
mod support;
