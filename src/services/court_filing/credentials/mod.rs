//! Envelope-encrypted Certificate Custody Vault (Cloud A3 preferred + opt-in A1) (#359, ADR 0079).

pub mod a1_inspect;
pub mod crypto;
pub mod lifecycle;
pub mod member_cpf;
pub mod store;
pub mod usage;

pub use a1_inspect::{InspectedA1Certificate, inspect_a1_for_member};
pub use crypto::{SecretBytes, SecretKey32, decrypt_field, encrypt_field, generate_dek, unwrap_dek, wrap_dek};
pub use lifecycle::{purge_and_pseudonymize_member, rotate_encrypted_fields};
pub use member_cpf::record_member_cpf;
pub use store::{
    EnrollA1Input, EnrollCloudA3Input, MAX_PFX_BYTES, MAX_PIN_CHARS, enroll_a1_certificate, enroll_cloud_a3,
    revoke_and_purge, set_firm_a1_custody,
};
pub(super) use usage::append_usage_log_tx;
pub use usage::{append_usage_log, decrypt_a1_material, list_active_for_actor, resolve_active_for_actor};
