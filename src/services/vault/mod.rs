//! Private, firm-scoped document storage. Objects are authenticated and encrypted before reaching a disk.

mod client_uploads;
mod disposal;
mod envelope;
mod external;
mod mime;
mod read;
mod rotate;
mod store;
mod versions;

pub use client_uploads::{mark_sent_by_client, original_contents, sent_by_client};
pub use disposal::{
    complete_source_cleanup, discard_object, erase_document_and_versions_in, erase_document_in, soft_delete,
};
pub use external::{import_external_bytes, insert_external_prepared};
pub use mime::{sniff_mime, sniff_multimodal_mime};
pub use read::{
    contents, record_download, record_view, rewrap_title_for_new_data_key, shown_title, title, title_of,
    title_or_number,
};
pub use rotate::rotate_encrypted_fields;
pub use store::{
    dispatch_rag_index, prepare_attachment_bytes, prepare_document, prepare_text_document, reserve_document_id,
    store_attachment_bytes, store_bytes, store_export_zip,
};
pub use versions::{
    PreparedVersion, by_filing_proof, insert_prepared, prepare_version_bytes, read_version_bytes,
    verify_object_integrity,
};

pub const MAX_DOCUMENT_BYTES: usize = 10 * 1024 * 1024;

pub const DOCUMENT_KINDS: [&str; 6] = [
    "contract",
    "petition",
    "power_of_attorney",
    "evidence",
    "receipt",
    "other",
];

pub struct NewDocument<'a> {
    pub title: &'a str,
    pub kind: &'a str,
    pub legal_case_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub uploaded_by_id: Option<i64>,
    pub retention_obligation: bool,
    pub source_filing_proof_id: Option<i64>,
    pub record_upload: bool,
}

pub struct ExternalSource<'a> {
    pub connector: &'a str,
    pub drive_id: &'a str,
    pub item_id: &'a str,
    pub etag: Option<&'a str>,
}

pub struct PreparedDocument {
    pub id: i64,
    pub firm_id: i64,
    pub title_encrypted: String,
    pub data_key_encrypted: String,
    pub disk: String,
    pub storage_path: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub sha256: String,
}
