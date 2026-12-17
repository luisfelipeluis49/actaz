//! Public institutional website (`site` area).
//!
//! Pages are built from the Figma file `z2gTtWLnKpaiJVD2WhbQLc`. The contact and
//! booking forms capture leads (`source = "website_form"`) for the firm resolved
//! from the request host, with purpose-specific opt-ins, a honeypot field and rate limiting.

mod assets;
mod chatbot;
mod forms;
mod pages;
mod seo;

pub use assets::{favicon, logo};
pub use chatbot::{ChatbotMessageForm, ChatbotTurn, store_chatbot_message};
pub use forms::{BookingForm, ChatbotLeadForm, ContactForm, store_booking, store_chatbot_lead, store_contact};
pub use pages::{booking, clients, contact, home, office, practice_area, practice_areas, privacy, robots, sitemap};

/// Practice areas shown on the site: (slug, pt-BR title).
pub use crate::support::practice_areas::PRACTICE_AREAS;
