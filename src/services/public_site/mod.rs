//! What the visitors of a firm's host may know about it (ADR 0091).
//!
//! The pages, the structured data, the sitemap and the website assistant all read [`PublicSite`]. It holds only data of
//! the firm that it was made from. A value that the firm has not published is absent: there is no default text.

mod mark;

pub use mark::{icon_svg, initials};

use serde::Serialize;

use crate::models::{Firm, PublishedLawyer};
use crate::support::br_phone::{display_phone, normalize_phone};
use crate::support::practice_areas::{PRACTICE_AREAS, practice_area_summary};

/// The area of a booking request that fits none of the published ones.
pub const OTHER_AREA: (&str, &str) = ("outro", "Outro assunto");

#[derive(Clone, Debug, Serialize)]
pub struct PublicSite {
    pub name: String,
    pub initials: String,
    /// The switch "Site público". Off, only the privacy notice is left.
    pub enabled: bool,
    pub phone: Option<PublicPhone>,
    pub email: Option<String>,
    pub address: Option<String>,
    pub office_hours: Option<String>,
    pub practice_areas: Vec<PublicArea>,
    pub lawyers: Vec<PublicLawyer>,
    /// Whether the firm has something to show on `/escritorio`.
    pub has_office: bool,
    /// Only for the demo firm: selects the designed pages.
    pub demo: Option<DemoLook>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PublicPhone {
    /// For a `tel:` link.
    pub number: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PublicArea {
    pub slug: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct PublicLawyer {
    pub name: String,
    pub registration: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct DemoLook {
    pub legal_name: String,
    pub tagline: String,
    pub closing_title: String,
    pub team_intro: String,
}

impl PublicSite {
    pub fn of(firm: &Firm) -> Self {
        if !firm.website_enabled {
            return Self::name_only(firm);
        }
        let content = firm.public_site_content.clone().unwrap_or_default();
        let phone = content
            .phone
            .or_else(|| firm.phone.as_deref().and_then(normalize_phone));
        let address = content.address.or_else(|| public_address(firm));
        let demo = content.demo.map(|demo| DemoLook {
            legal_name: demo.legal_name,
            tagline: demo.tagline,
            closing_title: demo.closing_title,
            team_intro: demo.team_intro,
        });
        Self {
            name: firm.name.clone(),
            initials: initials(&firm.name),
            enabled: true,
            phone: phone.map(|number| PublicPhone {
                text: display_phone(&number),
                number,
            }),
            email: content.email,
            address,
            office_hours: content.office_hours,
            practice_areas: areas(&content.practice_areas),
            has_office: demo.is_some() || !content.lawyers.is_empty() || firm.published_site_identity().is_some(),
            lawyers: content.lawyers.into_iter().map(PublicLawyer::from).collect(),
            demo,
        }
    }

    /// While the website is off, its data is not public either.
    fn name_only(firm: &Firm) -> Self {
        Self {
            name: firm.name.clone(),
            initials: initials(&firm.name),
            enabled: false,
            phone: None,
            email: None,
            address: None,
            office_hours: None,
            practice_areas: Vec::new(),
            lawyers: Vec::new(),
            has_office: false,
            demo: None,
        }
    }

    pub fn area(&self, slug: &str) -> Option<&PublicArea> {
        self.practice_areas.iter().find(|area| area.slug == slug)
    }

    /// The title of an area that a visitor may choose for a booking. A firm that has published no area gets every
    /// request, so its visitors are not limited to a list.
    pub fn booking_area_title(&self, slug: &str) -> Option<&'static str> {
        if slug == OTHER_AREA.0 {
            return Some(OTHER_AREA.1);
        }
        if self.practice_areas.is_empty() {
            return PRACTICE_AREAS
                .iter()
                .find(|(known, _)| *known == slug)
                .map(|(_, title)| *title);
        }
        self.area(slug).map(|area| area.title)
    }

    /// The pages that exist for this firm. The sitemap lists them, and every other content page answers 404.
    pub fn paths(&self) -> Vec<String> {
        let mut paths = vec!["/".to_owned()];
        if self.has_office {
            paths.push("/escritorio".to_owned());
        }
        if !self.practice_areas.is_empty() {
            paths.push("/atuacao".to_owned());
        }
        paths.extend(["/agendamento", "/clientes", "/contato", "/privacidade"].map(str::to_owned));
        paths.extend(self.practice_areas.iter().map(|area| format!("/atuacao/{}", area.slug)));
        paths
    }
}

impl From<PublishedLawyer> for PublicLawyer {
    fn from(lawyer: PublishedLawyer) -> Self {
        Self {
            registration: format!("OAB/{} {}", lawyer.state, lawyer.number),
            name: lawyer.name,
        }
    }
}

/// In the order of the list of areas, whatever the order of the choice.
fn areas(chosen: &[String]) -> Vec<PublicArea> {
    PRACTICE_AREAS
        .iter()
        .filter(|(slug, _)| chosen.iter().any(|chosen| chosen == slug))
        .map(|(slug, title)| PublicArea {
            slug,
            title,
            summary: practice_area_summary(slug),
        })
        .collect()
}

/// The address of the firm's documents, unless it is still a note such as "placeholder" or "confirmar".
fn public_address(firm: &Firm) -> Option<String> {
    let address = firm.address.as_deref()?.trim();
    let lower = address.to_lowercase();
    let unfinished = lower.contains("placeholder") || lower.contains("confirmar");
    let has_number = address.chars().any(|character| matches!(character, '1'..='9'));
    (!unfinished && has_number).then(|| address.to_owned())
}
