//! Public institutional website (`site` area).
//!
//! Every page shows only what the firm of the host has published (ADR 0091). The demo firm has the pages of the Figma
//! file `z2gTtWLnKpaiJVD2WhbQLc`, every other firm neutral ones. The contact and
//! booking forms capture leads (`source = "website_form"`) for the firm resolved
//! from the request host, with purpose-specific opt-ins, a honeypot field and rate limiting.

mod assets;
mod chatbot;
mod forms;
mod pages;
mod seo;

pub use assets::{favicon, initials_icon, logo};
pub use chatbot::{ChatbotMessageForm, ChatbotTurn, store_chatbot_message};
pub use forms::{BookingForm, ChatbotLeadForm, ContactForm, store_booking, store_chatbot_lead, store_contact};
pub use pages::{booking, clients, contact, home, office, practice_area, practice_areas, privacy, robots, sitemap};
