use super::*;

pub(super) async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let mut receipts = client_funds::receipts(ctx.firm.id).await?;
    hide_restricted_receipt_cases(&user, &ctx, &mut receipts).await?;
    let balances = client_funds::client_fund_balances(ctx.firm.id).await?;
    let statements = visible_statements(&user, &ctx).await?;
    let authorizations = visible_authorizations(&user, &ctx).await?;
    let (case_options, retention_agreements) = case_choices(&user, &ctx).await?;
    let fee_choices = visible_fee_choices(&user, &ctx, client_funds::fee_choices(ctx.firm.id).await?).await?;
    let clients = client_choices(&ctx).await?;
    let accounts = account_choices(&ctx).await?;
    let expense_options = expense_choices(&user, &ctx).await?;
    let fee_titles = visible_fee_titles(&user, &ctx, &case_options).await?;
    let can_manage = FinancePolicy::manage(&user, ctx.firm.id).await;
    let bank_details = bank_details_for_clients(&ctx, &clients, can_manage).await?;
    Ok(inertia::render("Erp/Finance/ClientFunds",props!{firm=>ctx.firm,receipts=>receipts,balances=>balances,statements=>statements,
        authorizations=>authorizations,retention_agreements=>retention_agreements,fee_titles=>fee_titles,fee_choices=>fee_choices,cases=>case_options,clients=>clients,accounts=>accounts,expenses=>expense_options,bank_details=>bank_details,can_manage=>can_manage})
        .without_ssr().encrypt_history(true).with_header("cache-control","private, no-store"))
}

/// Receipts on restricted cases keep their amounts but lose the case number and description.
async fn hide_restricted_receipt_cases(
    user: &User,
    ctx: &FirmContext,
    receipts: &mut [client_funds::ClientFundReceipt],
) -> laravel::Result<()> {
    for row in receipts {
        let Some(case_id) = row.legal_case_id else {
            continue;
        };
        if LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
            let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
            if case.is_sealed {
                SealedCaseView::record(user.id, &case, "client_fund_receipt").await?;
            }
            row.case_reference = Some(case_name(&case));
        } else {
            row.legal_case_id = None;
            row.case_reference = Some("Processo restrito".to_owned());
            row.description = "Processo restrito".to_owned();
        }
    }
    Ok(())
}

async fn visible_statements(
    user: &User,
    ctx: &FirmContext,
) -> laravel::Result<Vec<client_funds::ClientFundStatementRow>> {
    let mut visible = Vec::new();
    for statement in client_funds::statements(ctx.firm.id).await? {
        if statement_visible(user, ctx, statement.id).await? {
            visible.push(statement);
        }
    }
    Ok(visible)
}

/// A statement is visible only when the user can view every case behind its items and expenses.
pub(super) async fn statement_visible(user: &User, ctx: &FirmContext, statement_id: i64) -> laravel::Result<bool> {
    let items = client_funds::statement_items(ctx.firm.id, statement_id).await?;
    let mut can_view = true;
    for item in items {
        if let Some(case_id) = item.legal_case_id
            && !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await?
        {
            can_view = false;
            break;
        }
    }
    for expense in client_funds::statement_expenses(ctx.firm.id, statement_id).await? {
        if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(expense.legal_case_id)).await? {
            can_view = false;
            break;
        }
    }
    Ok(can_view)
}

async fn visible_authorizations(
    user: &User,
    ctx: &FirmContext,
) -> laravel::Result<Vec<client_funds::FeeAuthorizationRow>> {
    let mut visible = Vec::new();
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
        visible.push(authorization);
    }
    Ok(visible)
}

/// Case and retention-agreement choices for the new-statement form.
async fn case_choices(
    user: &User,
    ctx: &FirmContext,
) -> laravel::Result<(Vec<CaseChoice>, Vec<RetentionAgreementChoice>)> {
    let cases = LegalCase::query()
        .filter(LegalCase::visible_to(user.id, ctx.firm.id))
        .get()
        .await?;
    let validities = case_fees::agreement_validities(ctx.firm.id).await?;
    let mut case_options = Vec::new();
    let mut retention_agreements = Vec::new();
    for case in cases {
        let reference = case_name(&case);
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "client_fund_case_option").await?;
        }
        push_retention_choices(ctx, &case, (&reference, &validities), &mut retention_agreements).await?;
        case_options.push(CaseChoice {
            id: case.id,
            contact_id: case.contact_id,
            reference,
        });
    }
    Ok((case_options, retention_agreements))
}

/// The agreements with a clause, each with its days: the form offers those in force on the day of the transfer.
async fn push_retention_choices(
    ctx: &FirmContext,
    case: &LegalCase,
    (reference, validities): (&str, &HashMap<i64, case_fees::Validity>),
    out: &mut Vec<RetentionAgreementChoice>,
) -> laravel::Result<()> {
    for agreement in case_fees::agreements(ctx.firm.id, case.id).await? {
        if agreement.has_retention_clause
            && let Some(contact_id) = agreement.client_contact_id
            && let Some(days) = validities.get(&agreement.id)
        {
            out.push(RetentionAgreementChoice {
                id: agreement.id,
                legal_case_id: agreement.legal_case_id,
                contact_id,
                version: agreement.version,
                fee_kind: agreement.fee_kind,
                valid_from: days.from.to_string(),
                valid_until: days.until.map(|day| day.to_string()),
                case_reference: reference.to_owned(),
                reference: agreement
                    .contract_reference
                    .unwrap_or_else(|| format!("Acordo v{}", agreement.version)),
            });
        }
    }
    Ok(())
}

async fn client_choices(ctx: &FirmContext) -> laravel::Result<Vec<ClientChoice>> {
    let firm_id = ctx.firm.id;
    db::query!("SELECT id,name FROM contacts WHERE firm_id={firm_id} AND contact_type='client' ORDER BY name,id")
        .select_as::<ClientChoice>()
        .await
}

async fn account_choices(ctx: &FirmContext) -> laravel::Result<Vec<AccountChoice>> {
    Ok(finance::accounts(ctx.firm.id)
        .await?
        .into_iter()
        .map(|a| AccountChoice {
            id: a.id,
            name: a.name,
            kind: a.kind,
            active: a.active,
        })
        .collect())
}

/// Case expenses that a statement can pay now, each with what is left of it: the rules of `load_expenses_tx`.
async fn expense_choices(user: &User, ctx: &FirmContext) -> laravel::Result<Vec<ExpenseChoice>> {
    let firm_id = ctx.firm.id;
    let expenses=db::query!("SELECT e.id,lc.contact_id,c.name AS client_name,owed.cents::text AS amount_cents,e.legal_case_id
        FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
        JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
        CROSS JOIN LATERAL (SELECT case_expense_outstanding_cents(e.firm_id,e.id) AS cents) owed
        WHERE e.firm_id={firm_id} AND owed.cents>0 AND e.funding_state='adiantada_escritorio_pendente' AND e.status IN ('registrada','em_reembolso')
          AND e.reimbursable AND EXISTS(SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)
          AND e.invoice_id IS NULL AND e.client_fund_statement_id IS NULL
          AND NOT EXISTS(SELECT 1 FROM case_expense_title_links l
            JOIN finance_title_links tl ON tl.firm_id=l.firm_id AND tl.title_id=l.title_id AND tl.contact_id<>lc.contact_id
            WHERE l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active)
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
    Ok(expense_options)
}

/// An open fee title, with the cases of its invoice that the person may see.
#[derive(serde::Serialize)]
struct FeeTitleOption {
    #[serde(flatten)]
    title: client_funds::FeeRetentionTitleChoice,
    case_ids: Vec<i64>,
}

async fn visible_fee_titles(
    user: &User,
    ctx: &FirmContext,
    visible_cases: &[CaseChoice],
) -> laravel::Result<Vec<FeeTitleOption>> {
    let mut billed = client_funds::cases_of_invoiced_titles(ctx.firm.id).await?;
    billed.retain(|(_, case_id)| visible_cases.iter().any(|case| case.id == *case_id));
    let option = |title: client_funds::FeeRetentionTitleChoice| FeeTitleOption {
        case_ids: billed
            .iter()
            .filter(|(id, _)| *id == title.id)
            .map(|(_, case)| *case)
            .collect(),
        title,
    };
    let mut fee_titles = Vec::new();
    for title in client_funds::open_fee_retention_titles(ctx.firm.id).await? {
        let Some(case_id) = title.legal_case_id else {
            fee_titles.push(option(title));
            continue;
        };
        if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
            continue;
        }
        let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "client_fund_fee_title").await?;
        }
        fee_titles.push(option(title));
    }
    Ok(fee_titles)
}

/// Bank details are only read for users who can manage client funds. `None`: there are some, but no key opens them.
async fn bank_details_for_clients(
    ctx: &FirmContext,
    clients: &[ClientChoice],
    can_manage: bool,
) -> laravel::Result<Vec<(i64, Option<String>)>> {
    if !can_manage {
        return Ok(Vec::new());
    }
    let mut details = Vec::new();
    for client in clients {
        let stored = client_funds::bank_details(ctx.firm.id, client.id).await?;
        match stored.read("client_fund_bank_details", client.id) {
            Ok(None) => {}
            Ok(Some(value)) => details.push((client.id, Some(value.clone()))),
            Err(_) => details.push((client.id, None)),
        }
    }
    Ok(details)
}
