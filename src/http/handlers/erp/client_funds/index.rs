use super::*;

pub(super) async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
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
