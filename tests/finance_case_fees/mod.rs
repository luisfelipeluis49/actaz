use app::models::{Contact, Firm, LegalCase, User};
use app::services::{case_fees, finance, finance_books, finance_collection, payments};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::{self, query};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

mod access;
mod agreements;
mod destaque;
mod events;
mod ownership;
mod sucumbencia;

const OLD_KEY: &str = "fin-prev-key-1234567890123456789";

async fn setup() -> laravel::Result<(Firm, User, LegalCase, i64, i64)> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let client = create!(Contact::factory() {
        firm_id: firm.id,
        contact_type: "client",
        status: "active",
        name: "Cliente honorários",
    })
    .await?;
    let opposing = create!(Contact::factory() {
        firm_id: firm.id,
        contact_type: "lead",
        status: "active",
        name: "Parte adversa",
    })
    .await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(client.id),
        responsible_user_id: Some(admin.id),
        title: "Caso de honorários",
        case_number: Some("0000000-00.2027.8.26.0001"),
    })
    .await?;
    Ok((firm, admin, legal_case, client.id, opposing.id))
}

async fn member(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
            .scalar::<i64>()
            .await?
            .expect("seeded membership"),
    )
}

async fn permission_id(key: &str) -> laravel::Result<i64> {
    Ok(query!("SELECT id FROM permissions WHERE key={key}")
        .scalar::<i64>()
        .await?
        .expect("permission"))
}

async fn grant_permission(firm_id: i64, user_id: i64, key: &str) -> laravel::Result<()> {
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .expect("membership profile");
    let permission_id = permission_id(key).await?;
    query!("INSERT INTO profile_permission(profile_id,permission_id) VALUES({profile_id},{permission_id}) ON CONFLICT DO NOTHING")
        .insert().await?;
    Ok(())
}

async fn revoke_permission(firm_id: i64, user_id: i64, key: &str) -> laravel::Result<()> {
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .expect("membership profile");
    let permission_id = permission_id(key).await?;
    query!("DELETE FROM profile_permission WHERE profile_id={profile_id} AND permission_id={permission_id}")
        .delete()
        .await?;
    Ok(())
}

async fn account(firm_id: i64, actor: &User) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name: "Conta honorários",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2027-01-01",
            audit_user_id: actor.id,
        },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn event(
    firm_id: i64,
    actor: &User,
    case_id: i64,
    client_id: Option<i64>,
    opposing_id: Option<i64>,
    responsible: Option<i64>,
    kind: &str,
    amount_cents: i64,
) -> laravel::Result<i64> {
    case_fees::create_event(
        firm_id,
        case_fees::NewFeeEvent {
            case_id,
            agreement_id: None,
            kind,
            amount_cents,
            recognition_on: "2027-02-01",
            client_contact_id: client_id,
            opposing_contact_id: opposing_id,
            responsible_membership_id: responsible,
            evidence_reference: Some("Acórdão 123"),
            membership_id: member(firm_id, actor.id).await?,
            actor_id: actor.id,
        },
    )
    .await
}

async fn advance(
    firm_id: i64,
    actor: &User,
    event_id: i64,
    stage: &str,
    account_id: Option<i64>,
) -> laravel::Result<Option<i64>> {
    if stage == "receita_realizada" {
        let account_id = account_id.ok_or_else(|| laravel::abort(422))?;
        let title_rows = query!("SELECT ft.finance_title_id,t.amount_cents FROM case_fee_event_titles ft
            JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
            WHERE ft.firm_id={firm_id} AND ft.event_id={event_id} AND t.status<>'cancelado'
              AND NOT EXISTS(SELECT 1 FROM case_fee_event_titles child WHERE child.firm_id=ft.firm_id AND child.supersedes_id=ft.id)
            ORDER BY ft.id")
            .select_as::<(i64,i64)>().await?;
        let membership_id = member(firm_id, actor.id).await?;
        for (title_id, amount_cents) in title_rows {
            finance::settle_title(
                firm_id,
                title_id,
                finance::NewSettlement {
                    account_id,
                    principal_cents: amount_cents,
                    acrescimo_cents: 0,
                    desconto_cents: 0,
                    paid_on: "2027-03-12",
                    created_by: membership_id,
                    audit_user_id: actor.id,
                },
            )
            .await?;
        }
        return Ok(None);
    }
    case_fees::transition_event(
        firm_id,
        event_id,
        stage,
        "2027-03-01",
        "Mandado / liquidação 123",
        (stage == "cancelado").then_some("Erro de lançamento"),
        member(firm_id, actor.id).await?,
        actor.id,
    )
    .await
}

async fn receive_on(firm_id: i64, actor: &User, event_id: i64, on: &str) -> laravel::Result<Option<i64>> {
    case_fees::transition_event(
        firm_id,
        event_id,
        "a_receber",
        on,
        "Liquidação final 321",
        None,
        member(firm_id, actor.id).await?,
        actor.id,
    )
    .await
}

async fn event_ledger(firm_id: i64, event_id: i64) -> laravel::Result<Vec<(String, String, i64)>> {
    query!("SELECT c.code,e.direction,sum(e.amount_cents)::bigint FROM case_fee_event_titles ft
        JOIN finance_title_settlements s ON s.firm_id=ft.firm_id AND s.title_id=ft.finance_title_id AND s.reversed_by_entry_id IS NULL
        JOIN finance_entries e ON e.firm_id=s.firm_id AND e.id=s.entry_id
        JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
        WHERE ft.firm_id={firm_id} AND ft.event_id={event_id} GROUP BY c.code,e.direction ORDER BY c.code,e.direction")
        .select_as::<(String,String,i64)>().await
}

fn reported_revenue_cents(report: &finance_books::BooksReport) -> i64 {
    report
        .cash_basis
        .iter()
        .filter(|row| row.direction == "entrada")
        .map(|row| row.total_cents.parse::<i64>().unwrap_or_default())
        .sum()
}

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}
