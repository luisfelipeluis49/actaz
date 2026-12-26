use app::models::opportunity::Opportunity;
use app::models::proposal::Proposal;
use app::models::{Contact, Firm, User};
use laravel::db::query;
use laravel::testing::prelude::*;
use serde_json::Value;

mod lifecycle;
mod settings;
mod terms;
mod unreadable;

const MINIMUMS: &str = "/erp/crm/propostas/tabela-seccional";

const TEMPLATES: &str = "/erp/crm/propostas/modelos";

async fn setup(app: &Application) -> laravel::Result<(Firm, User, User, User, Opportunity)> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    query!("UPDATE firms SET public_site_identity = NULL WHERE id = {firm.id}")
        .update()
        .await?;
    let mut users = Vec::new();
    for prefix in ["admin", "colaborador", "supervisionado"] {
        users.push(
            User::query()
                .filter(User::email.eq(format!("{prefix}@gammarogoncalves.com.br")))
                .first_or_fail()
                .await?,
        );
    }
    let [admin, collaborator, supervised]: [User; 3] =
        users.try_into().unwrap_or_else(|_| unreachable!("three seeded users"));
    app.post("/erp/crm/contacts")
        .acting_as(&admin)
        .form([("name", "Pessoa de teste"), ("email", "proposal@example.test")])
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm.id) & Contact::name.eq("Pessoa de teste"))
        .first_or_fail()
        .await?;
    let opportunity = Opportunity::query()
        .filter(Opportunity::firm_id.eq(firm.id) & Opportunity::contact_id.eq(contact.id))
        .first_or_fail()
        .await?;
    Ok((firm, admin, collaborator, supervised, opportunity))
}

fn base(opportunity_id: i64) -> String {
    format!("/erp/crm/oportunidades/{opportunity_id}/propostas")
}

fn terms() -> Value {
    json!({
        "fee": {"mode": "fixo", "fixed_cents": 100000},
        "object": "Elaboração de parecer",
        "scope": "specific",
        "instance": "Primeira instância",
        "payment": "Pagamento em duas parcelas",
        "expenses_included": false,
        "court_costs_included": false,
        "settlement": "Honorários preservados em caso de acordo.",
        "sucumbencia": "Pertence ao advogado, salvo acordo em contrário.",
        "adjustment_termination": "Verificar o trabalho realizado na rescisão.",
        "validity_days": 30,
        "service_uf": "SP",
    })
}

async fn oab(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    query!(
        "INSERT INTO member_oab_registrations (firm_id, user_id, number, state, kind, active)
        VALUES ({firm_id}, {user_id}, '998881', 'SP', 'principal', true)"
    )
    .insert()
    .await?;
    Ok(())
}

async fn draft(app: &Application, admin: &User, opportunity: &Opportunity) -> laravel::Result<Proposal> {
    app.post(base(opportunity.id))
        .acting_as(admin)
        .json(json!({}))
        .await
        .assert_redirect();
    Proposal::query()
        .filter(Proposal::firm_id.eq(opportunity.firm_id) & Proposal::opportunity_id.eq(opportunity.id))
        .order_by(Proposal::id.desc())
        .first_or_fail()
        .await
}
