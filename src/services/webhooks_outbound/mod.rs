pub mod delivery;
pub mod management;
pub mod signing;
pub mod ssrf;
pub mod transport;

use serde::Serialize;

pub const EVENT_CASE_CREATED: &str = "case.created";
pub const EVENT_CASE_UPDATED: &str = "case.updated";
pub const EVENT_DEADLINE_CREATED: &str = "deadline.created";
pub const EVENT_DEADLINE_FILED: &str = "deadline.filed";
pub const EVENT_PUBLICATION_CAPTURED: &str = "publication.captured";
pub const EVENT_HEARING_SCHEDULED: &str = "hearing.scheduled";

#[derive(Clone, Debug, Serialize)]
pub struct EventDescriptor {
    pub key: &'static str,
    pub resource_type: &'static str,
    pub label_pt: &'static str,
    pub description_pt: &'static str,
}

pub const AVAILABLE_EVENTS: &[EventDescriptor] = &[
    EventDescriptor {
        key: EVENT_CASE_CREATED,
        resource_type: "legal_case",
        label_pt: "Processo criado",
        description_pt: "Disparado ao cadastrar um novo processo não sigiloso.",
    },
    EventDescriptor {
        key: EVENT_CASE_UPDATED,
        resource_type: "legal_case",
        label_pt: "Processo atualizado",
        description_pt: "Disparado ao atualizar um processo não sigiloso.",
    },
    EventDescriptor {
        key: EVENT_DEADLINE_CREATED,
        resource_type: "deadline",
        label_pt: "Prazo criado",
        description_pt: "Disparado ao registrar um prazo em processo não sigiloso.",
    },
    EventDescriptor {
        key: EVENT_DEADLINE_FILED,
        resource_type: "deadline",
        label_pt: "Prazo protocolado",
        description_pt: "Disparado ao protocolar um prazo em processo não sigiloso.",
    },
    EventDescriptor {
        key: EVENT_PUBLICATION_CAPTURED,
        resource_type: "publication",
        label_pt: "Publicação capturada",
        description_pt: "Disparado ao capturar uma publicação sem sigilo (somente IDs).",
    },
    EventDescriptor {
        key: EVENT_HEARING_SCHEDULED,
        resource_type: "hearing",
        label_pt: "Audiência agendada",
        description_pt: "Disparado ao agendar uma audiência em processo não sigiloso.",
    },
];

pub fn is_valid_event(event: &str) -> bool {
    AVAILABLE_EVENTS.iter().any(|descriptor| descriptor.key == event)
}

pub use delivery::{enqueue_event, process_due_deliveries, redeliver};
pub use management::{create_webhook, delete_webhook, rotate_encrypted_fields, rotate_secret, update_webhook};
pub use signing::{SIGNATURE_REPLAY_WINDOW_SECS, build_signature_header, compute_signature, verify_signature};
pub use ssrf::{ValidatedWebhookUrl, is_blocked_ip, resolve_and_validate, validate_webhook_url};
pub use transport::{
    NoNetworkWebhookTransport, ReqwestWebhookTransport, WebhookHttpRequest, WebhookHttpResponse, WebhookTransport,
    WebhookTransportError, WebhookTransportOverride,
};
