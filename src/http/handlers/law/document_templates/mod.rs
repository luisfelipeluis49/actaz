use laravel::prelude::*;

mod clauses;
mod generate;
mod index;
mod templates;

pub use clauses::{ClauseActiveForm, ClauseForm, ClauseVersionForm};
pub use generate::{GenerateForm, GenerateQuery};
pub use templates::{PublishForm, RevisionForm, TemplateForm, TemplateVersionForm};

use clauses::{set_clause_active, store_clause, store_clause_version};
use generate::{generate, generate_form, load_starter};
use index::index;
use templates::{publish, store_template, store_template_version, unpublish};

const PATH: &str = "/erp/juridico/modelos";
const STARTER_PREFIX: &str = "Modelo inicial: ";

pub fn routes(route: &mut Router) {
    route.get("/erp/juridico/modelos", index);
    route.post("/erp/juridico/modelos", store_template);
    route.post("/erp/juridico/modelos/clausulas", store_clause);
    route.post("/erp/juridico/modelos/clausulas/{id}/versoes", store_clause_version);
    route.post("/erp/juridico/modelos/clausulas/{id}/ativo", set_clause_active);
    route.post("/erp/juridico/modelos/carregar-iniciais", load_starter);
    route.post("/erp/juridico/modelos/{id}/versoes", store_template_version);
    route.post("/erp/juridico/modelos/{id}/publicar", publish);
    route.post("/erp/juridico/modelos/{id}/despublicar", unpublish);
    route.get("/erp/juridico/modelos/{id}/gerar", generate_form);
    route.post("/erp/juridico/modelos/{id}/gerar", generate);
}
