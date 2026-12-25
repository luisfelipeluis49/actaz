//! What a firm publishes on its public website (ADR 0091). `NULL` means that it has published nothing yet.

use laravel::db;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, db::Json)]
#[serde(default)]
pub struct PublicSiteContent {
    /// Grows with every save, so that an older tab cannot bring removed data back. 0 while nothing is saved.
    pub revision: u64,
    /// In the form of `normalize_phone`.
    pub phone: Option<String>,
    pub email: Option<String>,
    pub address: Option<String>,
    pub office_hours: Option<String>,
    /// Slugs of `support::practice_areas`.
    pub practice_areas: Vec<String>,
    pub lawyers: Vec<PublishedLawyer>,
    /// Only the demo seeder writes it. The settings page neither shows nor changes it.
    pub demo: Option<DemoWebsite>,
}

/// A lawyer that the firm chose to show. Never taken from the list of members.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishedLawyer {
    pub name: String,
    pub state: String,
    pub number: String,
}

/// The website that was designed for the demo firm: its presence selects the designed pages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DemoWebsite {
    pub legal_name: String,
    pub tagline: String,
    pub closing_title: String,
    pub team_intro: String,
    /// What the assistant may say about the firm besides its public data.
    pub assistant_knowledge: String,
}
