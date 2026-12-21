//! ActaZ product marketing website (`Marketing/*` Inertia pages, #210).
//!
//! Served strictly on `ACTAZ_MARKETING_HOST`, isolated from per-firm `Site/*` routes.

mod blog;
mod contact;
mod pages;

pub use contact::{MARKETING_CONTACT_FLASH_KEY, MarketingContactForm, store_contact};
pub use pages::{
    blog, blog_post, clientes, contato, empresa, home, llms, planos, produtos, recursos, robots, seguranca, sitemap,
    solucoes,
};
