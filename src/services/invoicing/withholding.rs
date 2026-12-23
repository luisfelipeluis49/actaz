use laravel::db::{self, Transaction};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Withholding {
    pub irrf_cents: i64,
    pub csrf_cents: i64,
    pub iss_cents: i64,
    pub csrf_cumulative_cents: i64,
    /// Rate behind `iss_cents`; `None` when no ISS was withheld.
    pub iss_rate_bps: Option<i32>,
}

// Keep the fiscal facts explicit: callers should be able to audit the exact inputs to each rule.
#[allow(clippy::too_many_arguments)]
pub fn calculate_withholding(
    gross_cents: i64,
    previous_month_gross_cents: i64,
    previous_month_csrf_cents: i64,
    legal_form: &str,
    tax_regime: &str,
    client_is_company: bool,
    iss_retention_bps: i32,
    iss_fixo: bool,
) -> Withholding {
    // TODO(#50): autonomous-lawyer IRPF/INSS calculations remain with the tomador and RPA workflow.
    if gross_cents <= 0 || legal_form == "autonomo_pf" || tax_regime == "simples_nacional" || !client_is_company {
        return Withholding {
            irrf_cents: 0,
            csrf_cents: 0,
            iss_cents: 0,
            csrf_cumulative_cents: 0,
            iss_rate_bps: None,
        };
    }
    let irrf = round_bps(gross_cents, 150);
    let irrf_cents = if irrf > 1_000 { irrf } else { 0 };
    let cumulative = round_bps(previous_month_gross_cents.saturating_add(gross_cents), 465);
    let csrf_cents = if cumulative > 1_000 {
        cumulative.saturating_sub(previous_month_csrf_cents).max(0)
    } else {
        0
    };
    let iss_cents = round_bps(gross_cents, if iss_fixo { 0 } else { iss_retention_bps });
    Withholding {
        irrf_cents,
        csrf_cents,
        iss_cents,
        csrf_cumulative_cents: cumulative,
        iss_rate_bps: (iss_cents > 0).then_some(iss_retention_bps),
    }
}

/// Withholding of an invoice of `gross_cents` issued on `issued_on`: the exact inputs emission uses (the firm's fiscal
/// facts, whether the client is a company, and the client's gross and CSRF already issued that month). Shared with the
/// read-only preview (#72) so the preview can never drift from what `emit` stores.
pub(super) async fn withholding_for(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    client_contact_id: i64,
    gross_cents: i64,
    issued_on: &str,
) -> laravel::Result<Withholding> {
    let fiscal = tx
        .query("SELECT legal_form,tax_regime,iss_retention_bps,iss_fixo FROM firms WHERE id=$1")
        .bind(firm_id)
        .select_one_as::<(String, String, i32, bool)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let is_company = tx
        .query("SELECT is_company FROM contacts WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(client_contact_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    let month_prior=tx.query("SELECT COALESCE(sum(gross_cents) FILTER (WHERE status='emitida'),0)::bigint,
            COALESCE(sum(csrf_cents),0)::bigint FROM invoices
            WHERE firm_id=$1 AND client_contact_id=$2 AND status IN ('emitida','cancelada')
              AND issued_on >= date_trunc('month',$3::date) AND issued_on < date_trunc('month',$3::date)+interval '1 month'")
            .bind(firm_id).bind(client_contact_id).bind(issued_on).select_one_as::<(i64,i64)>().await?.unwrap_or((0,0));
    Ok(calculate_withholding(
        gross_cents,
        month_prior.0,
        month_prior.1,
        &fiscal.0,
        &fiscal.1,
        is_company,
        fiscal.2,
        fiscal.3,
    ))
}

/// Read-only withholding preview of a draft invoice, as it would be issued today (#72). Changes nothing.
pub async fn preview_withholding(firm_id: i64, invoice_id: i64) -> laravel::Result<Option<WithholdingPreview>> {
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    db::transaction(async |tx| {
        let Some(client_contact_id) = tx
            .query("SELECT client_contact_id FROM invoices WHERE firm_id=$1 AND id=$2 AND status='rascunho'")
            .bind(firm_id)
            .bind(invoice_id)
            .scalar::<i64>()
            .await?
        else {
            return Ok(None);
        };
        // Same items as emission: manual items and reserved time entries are fees; expense items are reimbursements.
        let gross = tx
            .query(
                "SELECT COALESCE(sum(amount_cents),0)::bigint FROM invoice_items
                 WHERE firm_id=$1 AND invoice_id=$2 AND kind<>'despesa' AND (kind='manual' OR reservation_active)",
            )
            .bind(firm_id)
            .bind(invoice_id)
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        let tax = withholding_for(tx, firm_id, client_contact_id, gross, &today).await?;
        Ok(Some(WithholdingPreview {
            gross_cents: gross.to_string(),
            irrf_cents: tax.irrf_cents.to_string(),
            csrf_cents: tax.csrf_cents.to_string(),
            iss_cents: tax.iss_cents.to_string(),
            net_cents: (gross - tax.irrf_cents - tax.csrf_cents - tax.iss_cents).to_string(),
        }))
    })
    .await
}

#[derive(Debug, Serialize)]
pub struct WithholdingPreview {
    pub gross_cents: String,
    pub irrf_cents: String,
    pub csrf_cents: String,
    pub iss_cents: String,
    pub net_cents: String,
}

pub fn round_bps(cents: i64, basis_points: i32) -> i64 {
    ((i128::from(cents) * i128::from(basis_points) + 5_000) / 10_000) as i64
}

#[cfg(test)]
mod tests {
    use super::calculate_withholding;

    #[test]
    fn invoice_tax_thresholds_and_cumulative_month_are_exact() {
        let calc =
            |gross, previous| calculate_withholding(gross, previous, 0, "sociedade", "lucro_presumido", true, 0, false);
        assert_eq!(calc(1_000_000, 0).irrf_cents, 15_000);
        assert_eq!(calc(1_000_000, 0).csrf_cents, 46_500);
        assert_eq!(
            1_000_000 - calc(1_000_000, 0).irrf_cents - calc(1_000_000, 0).csrf_cents,
            938_500
        );
        assert_eq!(calc(50_000, 0).irrf_cents, 0);
        assert_eq!(calc(50_000, 0).csrf_cents, 2_325);
        assert_eq!(calc(20_000, 0).irrf_cents, 0);
        assert_eq!(calc(20_000, 0).csrf_cents, 0);
        assert_eq!(calc(15_000, 15_000).csrf_cents, 1_395);
    }
}
