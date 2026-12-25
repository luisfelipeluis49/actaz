//! The items of the drafts in the list, as the reader may see them.
use std::collections::BTreeMap;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FirmPolicy, FirmUser, LegalCase, SealedCaseView, User};
use crate::services::invoicing::{self, GENERIC_SERVICE, InvoiceItemRow, WithholdingPreview};

/// Items and withholding preview of every draft invoice in the list.
pub(super) async fn draft_details(
    user: &User,
    ctx: &FirmContext,
    invoices: &[invoicing::ListedInvoice],
) -> laravel::Result<(BTreeMap<i64, Vec<InvoiceItemRow>>, BTreeMap<i64, WithholdingPreview>)> {
    let firm_id = ctx.firm.id;
    let all_notes = FirmPolicy::manage_site_identity(user, &ctx.firm).await
        || FirmUser::user_has_permission(user.id, firm_id, "timesheet.approve").await?;
    let mut drafts = BTreeMap::new();
    // Read-only withholding preview of each draft (#72): the same rules and inputs emission applies.
    let mut withholding_previews = BTreeMap::new();
    let rows = invoices.iter().map(|listed| &listed.invoice);
    for invoice in rows.filter(|invoice| invoice.status == "rascunho") {
        let mut items = invoicing::draft_items(firm_id, invoice.id, (user.id, all_notes)).await?;
        for item in &mut items {
            hide_unseen_case(user, firm_id, item).await?;
        }
        drafts.insert(invoice.id, items);
        if let Some(preview) = invoicing::preview_withholding(firm_id, invoice.id).await? {
            withholding_previews.insert(invoice.id, preview);
        }
    }
    Ok((drafts, withholding_previews))
}

/// Who may not see the case reads only that there is an activity in it.
async fn hide_unseen_case(user: &User, firm_id: i64, item: &mut InvoiceItemRow) -> laravel::Result<()> {
    let Some(case_id) = item.legal_case_id.filter(|_| item.kind == "tempo") else {
        return Ok(());
    };
    if !LegalCase::can_view_id(user.id, firm_id, Some(case_id)).await? {
        item.description = GENERIC_SERVICE.to_owned();
        item.has_own_text = false;
        item.work_note = None;
        item.worked_on = None;
        return Ok(());
    }
    let case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    if case.is_sealed {
        SealedCaseView::record(user.id, &case, "invoice_draft_item").await?;
    }
    Ok(())
}
