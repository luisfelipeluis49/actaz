use laravel::auth::Authenticated;
use laravel::db::{self, FromRow};
use laravel::http::{Download, Request, Response};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::Value;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, LegalCase, SealedCaseView, User};
use crate::services::{case_fees, client_funds, crm_funnel::field_error, finance};

const PATH: &str = "/erp/financeiro/valores-de-terceiros";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route.post("/erp/financeiro/valores-de-terceiros/recebimentos", store_receipt);
    route.post("/erp/financeiro/valores-de-terceiros/autorizacoes", store_authorization);
    route.post(
        "/erp/financeiro/valores-de-terceiros/autorizacoes/{id}/revogar",
        revoke_authorization,
    );
    route.post("/erp/financeiro/valores-de-terceiros/prestacoes", store_statement);
    route.post(
        "/erp/financeiro/valores-de-terceiros/prestacoes/{id}/estornar",
        reverse_statement,
    );
    route.post(
        "/erp/financeiro/valores-de-terceiros/recebimentos/{id}/estornar",
        reverse_receipt,
    );
    route.get("/erp/financeiro/valores-de-terceiros/prestacoes.csv", export_statements);
    route.get("/erp/financeiro/valores-de-terceiros/prestacoes/{id}", show_statement);
    route.get(
        "/erp/financeiro/valores-de-terceiros/prestacoes/{id}/imprimir",
        print_statement,
    );
    route.post(
        "/erp/financeiro/valores-de-terceiros/clientes/{id}/dados-bancarios",
        save_bank_details,
    );
    route.delete(
        "/erp/financeiro/valores-de-terceiros/clientes/{id}/dados-bancarios",
        delete_bank_details,
    );
}

#[derive(Serialize, FromRow)]
struct ClientChoice {
    id: i64,
    name: String,
}

#[derive(Serialize)]
struct CaseChoice {
    id: i64,
    contact_id: Option<i64>,
    reference: String,
}

#[derive(Serialize)]
struct RetentionAgreementChoice {
    id: i64,
    legal_case_id: i64,
    contact_id: i64,
    version: i32,
    case_reference: String,
    reference: String,
}

#[derive(Serialize)]
struct ExpenseChoice {
    id: i64,
    contact_id: i64,
    client_name: String,
    amount_cents: String,
}

#[derive(Serialize)]
struct AccountChoice {
    id: i64,
    name: String,
    kind: String,
    active: bool,
}

async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let mut receipts = client_funds::receipts(ctx.firm.id).await?;
    for row in &mut receipts {
        if let Some(case_id) = row.legal_case_id {
            if LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
                let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
                if case.is_sealed {
                    SealedCaseView::record(user.id, &case, "client_fund_receipt").await?;
                    row.case_reference = case.text().case_number.or(Some("Processo restrito".to_owned()));
                } else {
                    row.case_reference = case.case_number;
                }
            } else {
                row.legal_case_id = None;
                row.case_reference = Some("Processo restrito".to_owned());
                row.description = "Processo restrito".to_owned();
            }
        }
    }
    let balances = client_funds::client_fund_balances(ctx.firm.id).await?;
    let mut statements = client_funds::statements(ctx.firm.id).await?;
    let mut visible_statements = Vec::new();
    for statement in statements {
        let items = client_funds::statement_items(ctx.firm.id, statement.id).await?;
        let mut can_view = true;
        for item in items {
            if let Some(case_id) = item.legal_case_id
                && !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await?
            {
                can_view = false;
                break;
            }
        }
        for expense in client_funds::statement_expenses(ctx.firm.id, statement.id).await? {
            if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(expense.legal_case_id)).await? {
                can_view = false;
                break;
            }
        }
        if can_view {
            visible_statements.push(statement);
        }
    }
    statements = visible_statements;
    let mut visible_authorizations = Vec::new();
    for authorization in client_funds::fee_authorizations(ctx.firm.id).await? {
        if let Some(case_id) = authorization.legal_case_id {
            if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
                continue;
            }
            let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
            if case.is_sealed {
                SealedCaseView::record(user.id, &case, "client_fund_authorization").await?;
            }
        }
        visible_authorizations.push(authorization);
    }
    let authorizations = visible_authorizations;
    let cases = LegalCase::query()
        .filter(LegalCase::visible_to(user.id, ctx.firm.id))
        .get()
        .await?;
    let mut case_options = Vec::new();
    let mut retention_agreements = Vec::new();
    for case in cases {
        let reference = case
            .text()
            .case_number
            .unwrap_or_else(|| "Processo restrito".to_owned());
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "client_fund_case_option").await?;
        }
        for agreement in case_fees::agreements(ctx.firm.id, case.id).await? {
            if agreement.has_retention_clause
                && let Some(contact_id) = agreement.client_contact_id
            {
                retention_agreements.push(RetentionAgreementChoice {
                    id: agreement.id,
                    legal_case_id: agreement.legal_case_id,
                    contact_id,
                    version: agreement.version,
                    case_reference: reference.clone(),
                    reference: agreement
                        .contract_reference
                        .unwrap_or_else(|| format!("Acordo v{}", agreement.version)),
                });
            }
        }
        case_options.push(CaseChoice {
            id: case.id,
            contact_id: case.contact_id,
            reference,
        });
    }
    let firm_id = ctx.firm.id;
    let clients =
        db::query!("SELECT id,name FROM contacts WHERE firm_id={firm_id} AND contact_type='client' ORDER BY name,id")
            .select_as::<ClientChoice>()
            .await?;
    let accounts = finance::accounts(ctx.firm.id)
        .await?
        .into_iter()
        .map(|a| AccountChoice {
            id: a.id,
            name: a.name,
            kind: a.kind,
            active: a.active,
        })
        .collect::<Vec<_>>();
    let expenses=db::query!("SELECT e.id,lc.contact_id,c.name AS client_name,e.amount_cents::text AS amount_cents,e.legal_case_id
        FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
        JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
        WHERE e.firm_id={firm_id} AND e.funding_state='adiantada_escritorio_pendente' AND e.status IN ('registrada','em_reembolso')
          AND e.reimbursable AND EXISTS(SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)
          AND NOT EXISTS(SELECT 1 FROM client_fund_statement_expenses s WHERE s.firm_id=e.firm_id AND s.expense_id=e.id)
        ORDER BY e.id")
        .select_as::<(i64,i64,String,String,i64)>().await?;
    let mut expense_options = Vec::new();
    for (id, contact_id, client_name, amount_cents, case_id) in expenses {
        if LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
            expense_options.push(ExpenseChoice {
                id,
                contact_id,
                client_name,
                amount_cents,
            });
        }
    }
    let mut fee_titles = Vec::new();
    for title in client_funds::open_fee_retention_titles(ctx.firm.id).await? {
        if let Some(case_id) = title.legal_case_id {
            if LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
                let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
                if case.is_sealed {
                    SealedCaseView::record(user.id, &case, "client_fund_fee_title").await?;
                }
                fee_titles.push(title);
            }
        } else {
            fee_titles.push(title);
        }
    }
    let can_manage = FinancePolicy::manage(&user, ctx.firm.id).await;
    let bank_details = if can_manage {
        let mut details = Vec::new();
        for client in &clients {
            if let Some(value) = client_funds::bank_details(ctx.firm.id, client.id).await? {
                details.push((client.id, value));
            }
        }
        details
    } else {
        Vec::new()
    };
    Ok(inertia::render("Erp/Finance/ClientFunds",props!{firm=>ctx.firm,receipts=>receipts,balances=>balances,statements=>statements,
        authorizations=>authorizations,retention_agreements=>retention_agreements,fee_titles=>fee_titles,cases=>case_options,clients=>clients,accounts=>accounts,expenses=>expense_options,bank_details=>bank_details,can_manage=>can_manage})
        .without_ssr().encrypt_history(true).with_header("cache-control","private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
struct ReceiptTargets {
    contact_id: Option<Value>,
    legal_case_id: Option<Value>,
    account_id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct ReceiptInput {
    contact_id: i64,
    legal_case_id: Option<i64>,
    account_id: i64,
    origin: String,
    gross_cents: String,
    cleared_on: String,
    description: String,
}

async fn store_receipt(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let targets: ReceiptTargets = request.parse()?;
    let contact_id = target_id(targets.contact_id.as_ref()).ok_or_else(|| laravel::abort(404))?;
    ensure_exists(ctx.firm.id, "contacts", contact_id).await?;
    let case_id = target_id(targets.legal_case_id.as_ref());
    if let Some(case_id) = case_id {
        let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
        if legal_case.contact_id != Some(contact_id) {
            return Err(laravel::abort(404));
        }
        if legal_case.is_sealed {
            SealedCaseView::record(user.id, &legal_case, "client_fund_receipt").await?;
        }
    }
    let account_id = target_id(targets.account_id.as_ref()).ok_or_else(|| laravel::abort(404))?;
    ensure_exists(ctx.firm.id, "finance_accounts", account_id).await?;
    let input: ReceiptInput = request.validate().await?;
    if input.contact_id != contact_id || input.legal_case_id != case_id || input.account_id != account_id {
        return Err(laravel::abort(404));
    }
    let cents = input
        .gross_cents
        .parse::<i64>()
        .ok()
        .filter(|c| *c > 0)
        .ok_or_else(|| field_error("gross_cents", "Informe o valor em centavos."))?;
    client_funds::create_receipt(
        ctx.firm.id,
        client_funds::NewReceipt {
            contact_id,
            legal_case_id: case_id,
            origin: &input.origin,
            gross_cents: cents,
            cleared_on: &input.cleared_on,
            description: &input.description,
            account_id,
            created_by: ctx.membership.id,
            audit_user_id: user.id,
        },
    )
    .await?;
    Ok(Redirect::to(PATH))
}

#[laravel::input]
#[validate(authenticated)]
struct AuthorizationTargets {
    contact_id: Option<Value>,
    legal_case_id: Option<Value>,
}
#[laravel::input]
#[validate(authenticated)]
struct AuthorizationInput {
    contact_id: i64,
    legal_case_id: Option<i64>,
    kind: String,
    document_reference: String,
    clause: Option<String>,
    signed_on: Option<String>,
}

async fn store_authorization(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let targets: AuthorizationTargets = request.parse()?;
    let contact_id = target_id(targets.contact_id.as_ref()).ok_or_else(|| laravel::abort(404))?;
    ensure_exists(ctx.firm.id, "contacts", contact_id).await?;
    let case_id = target_id(targets.legal_case_id.as_ref());
    if let Some(case_id) = case_id {
        let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
        if case.contact_id != Some(contact_id) {
            return Err(laravel::abort(404));
        }
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "client_fund_authorization").await?;
        }
    }
    let input: AuthorizationInput = request.validate().await?;
    if input.contact_id != contact_id || input.legal_case_id != case_id {
        return Err(laravel::abort(404));
    }
    client_funds::create_fee_authorization(
        ctx.firm.id,
        contact_id,
        case_id,
        &input.kind,
        &input.document_reference,
        input.clause.as_deref(),
        input.signed_on.as_deref(),
        ctx.membership.id,
        user.id,
    )
    .await?;
    Ok(Redirect::to(PATH))
}

async fn revoke_authorization(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "fee_retention_authorizations", id).await?;
    let firm_id = ctx.firm.id;
    let case_id =
        db::query!("SELECT legal_case_id FROM fee_retention_authorizations WHERE firm_id={firm_id} AND id={id}")
            .scalar::<Option<i64>>()
            .await?
            .flatten();
    if let Some(case_id) = case_id {
        let case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "client_fund_authorization").await?;
        }
    }
    client_funds::revoke_fee_authorization(ctx.firm.id, id, user.id).await?;
    Ok(Redirect::to(PATH))
}

#[laravel::input]
#[validate(authenticated)]
struct ReversalInput {
    reversed_on: String,
    reason: String,
}

async fn reverse_statement(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "client_fund_statements", id).await?;
    for item in client_funds::statement_items(ctx.firm.id, id).await? {
        if let Some(case_id) = item.legal_case_id {
            let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
            if case.is_sealed {
                SealedCaseView::record(user.id, &case, "client_fund_statement_reversal").await?;
            }
        }
    }
    for expense in client_funds::statement_expenses(ctx.firm.id, id).await? {
        let case = LegalCase::find_visible(user.id, ctx.firm.id, expense.legal_case_id).await?;
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "client_fund_statement_reversal").await?;
        }
    }
    let input: ReversalInput = request.validate().await?;
    client_funds::reverse_statement(
        ctx.firm.id,
        id,
        client_funds::NewReversal {
            reversed_on: &input.reversed_on,
            reason: &input.reason,
            created_by: ctx.membership.id,
            audit_user_id: user.id,
        },
    )
    .await?;
    Ok(Redirect::to(format!("{PATH}/prestacoes/{id}")))
}

async fn reverse_receipt(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "client_fund_receipts", id).await?;
    let firm_id = ctx.firm.id;
    let case_id = db::query!("SELECT legal_case_id FROM client_fund_receipts WHERE firm_id={firm_id} AND id={id}")
        .scalar::<Option<i64>>()
        .await?
        .flatten();
    if let Some(case_id) = case_id {
        let case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "client_fund_receipt_reversal").await?;
        }
    }
    let input: ReversalInput = request.validate().await?;
    client_funds::reverse_receipt(
        ctx.firm.id,
        id,
        client_funds::NewReversal {
            reversed_on: &input.reversed_on,
            reason: &input.reason,
            created_by: ctx.membership.id,
            audit_user_id: user.id,
        },
    )
    .await?;
    Ok(Redirect::to(PATH))
}

#[laravel::input]
#[validate(authenticated)]
struct StatementTargets {
    receipt_ids: Vec<Value>,
    authorization_id: Option<Value>,
    case_fee_agreement_id: Option<Value>,
    expense_ids: Vec<Value>,
    fee_title_ids: Option<Vec<Value>>,
    holding_account_id: Option<Value>,
    firm_account_id: Option<Value>,
    destination_account_id: Option<Value>,
}
#[laravel::input]
#[validate(authenticated)]
struct StatementInput {
    receipt_ids: Vec<i64>,
    authorization_id: Option<i64>,
    case_fee_agreement_id: Option<i64>,
    fee_cents: String,
    expense_ids: Vec<i64>,
    fee_title_ids: Option<Vec<i64>>,
    confirm_free_standing_fee_retention: Option<bool>,
    tax_cents: String,
    tax_description: Option<String>,
    holding_account_id: i64,
    firm_account_id: i64,
    destination_account_id: i64,
    transferred_on: String,
    proof_reference: String,
}

async fn store_statement(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let targets: StatementTargets = request.parse()?;
    let receipt_ids = target_ids(&targets.receipt_ids)?;
    if receipt_ids.is_empty() {
        return Err(field_error("receipt_ids", "Selecione recibos."));
    }
    for id in &receipt_ids {
        ensure_exists(ctx.firm.id, "client_fund_receipts", *id).await?;
    }
    if let Some(id) = target_id(targets.authorization_id.as_ref()) {
        ensure_exists(ctx.firm.id, "fee_retention_authorizations", id).await?;
        let firm_id = ctx.firm.id;
        let legal_case_id =
            db::query!("SELECT legal_case_id FROM fee_retention_authorizations WHERE firm_id={firm_id} AND id={id}")
                .scalar::<Option<i64>>()
                .await?
                .flatten();
        if let Some(case_id) = legal_case_id {
            let case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
            if case.is_sealed {
                SealedCaseView::record(user.id, &case, "client_fund_statement").await?;
            }
        }
    }
    let case_fee_agreement_id = target_id(targets.case_fee_agreement_id.as_ref());
    if let Some(id) = case_fee_agreement_id {
        ensure_exists(ctx.firm.id, "case_fee_agreements", id).await?;
        let firm_id = ctx.firm.id;
        let case_id = db::query!("SELECT legal_case_id FROM case_fee_agreements WHERE firm_id={firm_id} AND id={id}")
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "client_fund_statement").await?;
        }
    }
    let expense_ids = target_ids(&targets.expense_ids)?;
    for id in &expense_ids {
        ensure_exists(ctx.firm.id, "case_expenses", *id).await?;
        let firm_id = ctx.firm.id;
        let expense_id = *id;
        let case_id = db::query!("SELECT legal_case_id FROM case_expenses WHERE firm_id={firm_id} AND id={expense_id}")
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
        if legal_case.is_sealed {
            SealedCaseView::record(user.id, &legal_case, "client_fund_statement").await?;
        }
    }
    let fee_title_ids = target_ids(targets.fee_title_ids.as_deref().unwrap_or_default())?;
    for id in &fee_title_ids {
        ensure_exists(ctx.firm.id, "finance_titles", *id).await?;
        let firm_id = ctx.firm.id;
        let title_id = *id;
        let case_id =
            db::query!("SELECT legal_case_id FROM finance_title_links WHERE firm_id={firm_id} AND title_id={title_id}")
                .scalar::<Option<i64>>()
                .await?
                .ok_or_else(|| laravel::abort(404))?;
        if let Some(case_id) = case_id {
            let case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
            if case.is_sealed {
                SealedCaseView::record(user.id, &case, "client_fund_fee_title").await?;
            }
        }
    }
    let holding = target_id(targets.holding_account_id.as_ref()).ok_or_else(|| laravel::abort(404))?;
    ensure_exists(ctx.firm.id, "finance_accounts", holding).await?;
    let firm_account = target_id(targets.firm_account_id.as_ref()).ok_or_else(|| laravel::abort(404))?;
    ensure_exists(ctx.firm.id, "finance_accounts", firm_account).await?;
    let destination = target_id(targets.destination_account_id.as_ref()).ok_or_else(|| laravel::abort(404))?;
    ensure_exists(ctx.firm.id, "finance_accounts", destination).await?;
    for id in &receipt_ids {
        let firm_id = ctx.firm.id;
        let receipt_id = *id;
        let case_id =
            db::query!("SELECT legal_case_id FROM client_fund_receipts WHERE firm_id={firm_id} AND id={receipt_id}")
                .scalar::<Option<i64>>()
                .await?
                .flatten();
        if let Some(case_id) = case_id {
            let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
            if case.is_sealed {
                SealedCaseView::record(user.id, &case, "client_fund_statement").await?;
            }
        }
    }
    let input: StatementInput = request.validate().await?;
    if input.receipt_ids != receipt_ids
        || input.authorization_id != target_id(targets.authorization_id.as_ref())
        || input.case_fee_agreement_id != case_fee_agreement_id
        || input.expense_ids != expense_ids
        || input.fee_title_ids.as_deref().unwrap_or_default() != fee_title_ids
        || input.holding_account_id != holding
        || input.firm_account_id != firm_account
        || input.destination_account_id != destination
    {
        return Err(laravel::abort(404));
    }
    let fee = input
        .fee_cents
        .parse::<i64>()
        .ok()
        .filter(|n| *n >= 0)
        .ok_or_else(|| field_error("fee_cents", "Informe um valor válido."))?;
    let tax = input
        .tax_cents
        .parse::<i64>()
        .ok()
        .filter(|n| *n >= 0)
        .ok_or_else(|| field_error("tax_cents", "Informe um valor válido."))?;
    if input.authorization_id.is_some() && case_fee_agreement_id.is_some() {
        return Err(field_error(
            "authorization_id",
            "Escolha uma única base para a retenção de honorários.",
        ));
    }
    if let Some(auth_id) = input.authorization_id {
        let requester_user_id = db::query!(
            "SELECT fu.user_id FROM fee_retention_authorizations a
             JOIN firm_user fu ON fu.firm_id = a.firm_id AND fu.id = a.created_by
             WHERE a.firm_id = {ctx.firm.id} AND a.id = {auth_id}"
        )
        .scalar::<i64>()
        .await?;
        crate::services::sod::enforce(
            ctx.firm.id,
            user.id,
            requester_user_id.or(Some(user.id)),
            crate::services::sod::SodRule::ClientFundsRelease,
            "FeeRetentionAuthorization",
            auth_id,
        )
        .await?;
    } else if let Some(agreement_id) = case_fee_agreement_id {
        let creator_user_id = db::query!(
            "SELECT fu.user_id FROM case_fee_agreements a
             JOIN firm_user fu ON fu.firm_id = a.firm_id AND fu.id = a.created_by
             WHERE a.firm_id = {ctx.firm.id} AND a.id = {agreement_id}"
        )
        .scalar::<i64>()
        .await?;
        crate::services::sod::enforce(
            ctx.firm.id,
            user.id,
            creator_user_id.or(Some(user.id)),
            crate::services::sod::SodRule::ClientFundsRelease,
            "CaseFeeAgreement",
            agreement_id,
        )
        .await?;
    } else if let Some(&first_receipt_id) = receipt_ids.first() {
        let mut creators = Vec::with_capacity(receipt_ids.len());
        for &rid in &receipt_ids {
            if let Some(uid) = db::query!(
                "SELECT fu.user_id FROM client_fund_receipts r
                 JOIN firm_user fu ON fu.firm_id = r.firm_id AND fu.id = r.created_by
                 WHERE r.firm_id = {ctx.firm.id} AND r.id = {rid}"
            )
            .scalar::<i64>()
            .await?
            {
                creators.push(uid);
            }
        }
        let creator_user_id = if creators.is_empty() || creators.contains(&user.id) {
            Some(user.id)
        } else {
            creators.first().copied()
        };
        crate::services::sod::enforce(
            ctx.firm.id,
            user.id,
            creator_user_id,
            crate::services::sod::SodRule::ClientFundsRelease,
            "ClientFundReceipt",
            first_receipt_id,
        )
        .await?;
    }
    let statement = client_funds::NewStatement {
        receipt_ids: &receipt_ids,
        fee_cents: fee,
        authorization_id: input.authorization_id,
        expense_ids: &expense_ids,
        tax_cents: tax,
        tax_description: input.tax_description.as_deref(),
        holding_account_id: holding,
        firm_account_id: firm_account,
        destination_account_id: destination,
        transferred_on: &input.transferred_on,
        proof_reference: &input.proof_reference,
        created_by: ctx.membership.id,
        audit_user_id: user.id,
    };
    let confirmed = input.confirm_free_standing_fee_retention.unwrap_or(false);
    let id = if let Some(agreement_id) = case_fee_agreement_id {
        client_funds::create_statement_with_case_fee_agreement_and_titles(
            ctx.firm.id,
            agreement_id,
            statement,
            &fee_title_ids,
            confirmed,
        )
        .await?
    } else if fee_title_ids.is_empty() {
        client_funds::create_statement_confirmed_free_standing(ctx.firm.id, statement, confirmed).await?
    } else {
        client_funds::create_statement_with_fee_titles(ctx.firm.id, statement, &fee_title_ids).await?
    };
    Ok(Redirect::to(format!("{PATH}/prestacoes/{id}")))
}

async fn show_statement(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    render_statement(user, id, "Erp/Finance/ClientFundStatement").await
}
async fn print_statement(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    render_statement(user, id, "Erp/Finance/ClientFundPrint").await
}

async fn render_statement(user: User, id: i64, component: &str) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "client_fund_statements", id).await?;
    let statement = client_funds::statement(ctx.firm.id, id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let mut items = client_funds::statement_items(ctx.firm.id, id).await?;
    for item in &mut items {
        if let Some(case_id) = item.legal_case_id {
            if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
                return Err(laravel::abort(404));
            }
            let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
            if case.is_sealed {
                SealedCaseView::record(user.id, &case, "client_fund_statement").await?;
            }
            item.case_reference = case.text().case_number.or(Some("Processo restrito".to_owned()));
        }
    }
    let mut expenses = client_funds::statement_expenses(ctx.firm.id, id).await?;
    for expense in &mut expenses {
        if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(expense.legal_case_id)).await? {
            return Err(laravel::abort(404));
        }
        let case = LegalCase::find_visible(user.id, ctx.firm.id, expense.legal_case_id).await?;
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "client_fund_statement").await?;
        }
        expense.case_reference = case.text().case_number.or(Some("Processo restrito".to_owned()));
    }
    let can_manage = user.authorize(FinancePolicy::manage, ctx.firm.id).await.is_ok();
    Ok(inertia::render(
        component,
        props! {firm=>ctx.firm,statement=>statement,items=>items,expenses=>expenses,can_manage=>can_manage},
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn export_statements(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
    let mut rows = Vec::new();
    for row in client_funds::statements(ctx.firm.id).await? {
        let items = client_funds::statement_items(ctx.firm.id, row.id).await?;
        let expenses = client_funds::statement_expenses(ctx.firm.id, row.id).await?;
        let mut can_view = true;
        for item in &items {
            if let Some(case_id) = item.legal_case_id {
                if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
                    can_view = false;
                    break;
                }
                let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
                if case.is_sealed {
                    SealedCaseView::record(user.id, &case, "client_fund_statement_csv").await?;
                }
            }
        }
        for expense in &expenses {
            if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(expense.legal_case_id)).await? {
                can_view = false;
                break;
            }
            let case = LegalCase::find_visible(user.id, ctx.firm.id, expense.legal_case_id).await?;
            if case.is_sealed {
                SealedCaseView::record(user.id, &case, "client_fund_statement_csv").await?;
            }
        }
        if can_view {
            rows.push((row, items, expenses));
        }
    }
    let mut csv = csv_row(&[
        "tipo",
        "prestacao",
        "cliente",
        "recibo",
        "origem",
        "credito_em",
        "processo",
        "bruto_centavos",
        "honorarios_centavos",
        "autorizacao",
        "despesa_id",
        "despesa_centavos",
        "tributos_centavos",
        "liquido_centavos",
        "transferido_em",
        "comprovante",
    ]);
    let row_count = rows.len();
    for (row, items, expenses) in rows {
        let reference = format!("{}/{:04}", row.year, row.number);
        let authorization = items
            .iter()
            .find_map(|item| item.authorization_reference.clone())
            .unwrap_or_default();
        csv.push_str(&csv_row(&[
            "prestacao".to_owned(),
            reference.clone(),
            row.client_name.clone(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            row.gross_cents.clone(),
            row.fees_cents.clone(),
            authorization.clone(),
            String::new(),
            row.expenses_cents.clone(),
            row.tax_cents.clone(),
            row.net_cents.clone(),
            row.transferred_on.clone(),
            row.proof_reference.clone(),
        ]));
        for item in items {
            csv.push_str(&csv_row(&[
                "recibo".to_owned(),
                reference.clone(),
                row.client_name.clone(),
                item.receipt_id.to_string(),
                item.origin,
                item.cleared_on,
                item.case_reference.unwrap_or_default(),
                item.gross_cents,
                item.fee_cents,
                item.authorization_reference.unwrap_or_default(),
                String::new(),
                item.expense_cents,
                item.tax_cents,
                item.net_cents,
                row.transferred_on.clone(),
                row.proof_reference.clone(),
            ]));
        }
        for expense in expenses {
            csv.push_str(&csv_row(&[
                "despesa".to_owned(),
                reference.clone(),
                row.client_name.clone(),
                String::new(),
                expense.category_name,
                String::new(),
                expense.case_reference.unwrap_or_default(),
                String::new(),
                String::new(),
                String::new(),
                expense.expense_id.to_string(),
                expense.amount_cents,
                String::new(),
                String::new(),
                row.transferred_on.clone(),
                row.proof_reference.clone(),
            ]));
        }
    }
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "client_funds_csv", row_count).await?;
    Ok(Download::new("prestacoes-de-contas.csv", csv.into_bytes())
        .content_type("text/csv; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

fn csv_row(values: &[impl AsRef<str>]) -> String {
    let mut line = values
        .iter()
        .map(|value| client_funds::csv_cell(value.as_ref()))
        .collect::<Vec<_>>()
        .join(",");
    line.push_str("\r\n");
    line
}

#[laravel::input]
#[validate(authenticated)]
struct BankDetailsInput {
    details: String,
}
async fn save_bank_details(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "contacts", id).await?;
    let input: BankDetailsInput = request.validate().await?;
    client_funds::set_bank_details(ctx.firm.id, id, &input.details, user.id).await?;
    Ok(Redirect::to(PATH))
}
async fn delete_bank_details(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "contacts", id).await?;
    client_funds::delete_bank_details(ctx.firm.id, id, user.id).await?;
    Ok(Redirect::to(PATH))
}

fn target_id(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number.as_i64(),
        Value::String(id) => id.parse().ok(),
        _ => None,
    }
}
fn target_ids(values: &[Value]) -> laravel::Result<Vec<i64>> {
    values
        .iter()
        .map(|value| target_id(Some(value)).ok_or_else(|| laravel::abort(404)))
        .collect()
}
async fn ensure_exists(firm_id: i64, table: &'static str, id: i64) -> laravel::Result<()> {
    let found = match table {
        "contacts" => !db::query!("SELECT id FROM contacts WHERE firm_id={firm_id} AND id={id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "legal_cases" => !db::query!("SELECT id FROM legal_cases WHERE firm_id={firm_id} AND id={id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "finance_accounts" => !db::query!("SELECT id FROM finance_accounts WHERE firm_id={firm_id} AND id={id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "client_fund_receipts" => {
            !db::query!("SELECT id FROM client_fund_receipts WHERE firm_id={firm_id} AND id={id}")
                .select_as::<(i64,)>()
                .await?
                .is_empty()
        }
        "fee_retention_authorizations" => {
            !db::query!("SELECT id FROM fee_retention_authorizations WHERE firm_id={firm_id} AND id={id}")
                .select_as::<(i64,)>()
                .await?
                .is_empty()
        }
        "case_expenses" => !db::query!("SELECT id FROM case_expenses WHERE firm_id={firm_id} AND id={id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "client_fund_statements" => {
            !db::query!("SELECT id FROM client_fund_statements WHERE firm_id={firm_id} AND id={id}")
                .select_as::<(i64,)>()
                .await?
                .is_empty()
        }
        _ => false,
    };
    if !found {
        return Err(laravel::abort(404));
    }
    Ok(())
}
