use super::*;

pub(super) async fn distribute_realized_sucumbencia(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    event_id: i64,
    case_id: i64,
    paid_on: &str,
    membership_id: i64,
    actor_id: i64,
) -> laravel::Result<()> {
    let rows = realized_title_rows(tx, firm_id, event_id).await?;
    for row in rows {
        let lawyer = LawyerShare {
            firm_id,
            event_id,
            case_id,
            amount: row.3,
            paid_on,
            membership_id,
            actor_id,
        };
        distribute_row(tx, lawyer, row).await?;
    }
    audit_tx(
        tx,
        firm_id,
        actor_id,
        "finance.sucumbencia.distributed",
        "CaseFeeEvent",
        event_id,
        json!({"kind":"sucumbencia"}),
    )
    .await?;
    Ok(())
}

/// Records one title line's distribution; a lawyer's line also creates the payable.
async fn distribute_row(
    tx: &mut Transaction<'_>,
    lawyer: LawyerShare<'_>,
    (owner, member_id, category, amount): (String, Option<i64>, String, i64),
) -> laravel::Result<()> {
    let (payable, record_lawyer_distribution) = if owner == "lawyer" {
        lawyer_payable(tx, &lawyer).await?
    } else {
        (None, true)
    };
    if record_lawyer_distribution {
        let details = DistributionDetails {
            member_id,
            owner: &owner,
            amount_cents: amount,
            category: &category,
            finance_title_id: payable,
        };
        record_distribution(tx, lawyer.firm_id, lawyer.event_id, details).await?;
    }
    Ok(())
}

/// Reads the event's live title lines as `(owner, member, category, amount)`, skipping superseded ones.
async fn realized_title_rows(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    event_id: i64,
) -> laravel::Result<Vec<(String, Option<i64>, String, i64)>> {
    tx.query("SELECT ft.owner_kind,ft.member_id,ft.category_code,ft.amount_cents
        FROM case_fee_event_titles ft JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
        WHERE ft.firm_id=$1 AND ft.event_id=$2 AND t.status<>'cancelado'
          AND NOT EXISTS(SELECT 1 FROM case_fee_event_titles child WHERE child.firm_id=ft.firm_id AND child.supersedes_id=ft.id)
        ORDER BY ft.id")
        .bind(firm_id).bind(event_id).select_as::<(String,Option<i64>,String,i64)>().await
}

/// Inputs for one lawyer-owned sucumbência share.
struct LawyerShare<'a> {
    firm_id: i64,
    event_id: i64,
    case_id: i64,
    amount: i64,
    paid_on: &'a str,
    membership_id: i64,
    actor_id: i64,
}

/// Returns the live lawyer payable title for the event, creating one when none exists.
/// The bool is false when an existing payable was reused, so no new distribution row is written.
async fn lawyer_payable(tx: &mut Transaction<'_>, share: &LawyerShare<'_>) -> laravel::Result<(Option<i64>, bool)> {
    let existing = tx.query("SELECT d.finance_title_id FROM case_fee_distributions d JOIN finance_titles pt ON pt.firm_id=d.firm_id AND pt.id=d.finance_title_id
                WHERE d.firm_id=$1 AND d.event_id=$2 AND d.owner_kind='lawyer' AND pt.status<>'cancelado'
                ORDER BY d.id DESC LIMIT 1")
        .bind(share.firm_id).bind(share.event_id).scalar::<i64>().await?;
    if let Some(title_id) = existing {
        return Ok((Some(title_id), false));
    }
    let title_id = create_sucumbencia_payable_title(
        tx,
        share.firm_id,
        share.case_id,
        share.amount,
        share.paid_on,
        share.membership_id,
        share.actor_id,
    )
    .await?;
    Ok((Some(title_id), true))
}

pub(super) struct DistributionDetails<'a> {
    pub(super) member_id: Option<i64>,
    pub(super) owner: &'a str,
    pub(super) amount_cents: i64,
    pub(super) category: &'a str,
    pub(super) finance_title_id: Option<i64>,
}

pub(super) async fn record_distribution(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    event_id: i64,
    details: DistributionDetails<'_>,
) -> laravel::Result<()> {
    tx.query("INSERT INTO case_fee_distributions(firm_id,event_id,member_id,owner_kind,amount_cents,category_code,finance_title_id) VALUES($1,$2,$3,$4,$5,$6,$7)")
        .bind(firm_id).bind(event_id).bind(details.member_id).bind(details.owner).bind(details.amount_cents).bind(details.category).bind(details.finance_title_id).insert().await?;
    Ok(())
}

/// Creates the lawyer-owed payable (passivo) for a sucumbência share and stores its final description.
pub(super) async fn create_sucumbencia_payable_title(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    case_id: i64,
    amount_cents: i64,
    due_on: &str,
    membership_id: i64,
    actor_id: i64,
) -> laravel::Result<i64> {
    let category_id = tx
        .query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code='sucumbencia_devida_advogado' AND nature='passivo_terceiros' AND active")
        .bind(firm_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
    let competence = format!("{}-01", &due_on[..7]);
    let placeholder = placeholder_description(due_on);
    let title_id = finance::create_title_in_transaction(
        tx,
        firm_id,
        NewTitle {
            kind: "pagar",
            category_id,
            default_account_id: None,
            contact_id: None,
            legal_case_id: Some(case_id),
            description: &placeholder,
            document_number: None,
            issued_on: due_on,
            due_on,
            competence_month: &competence,
            amount_cents,
            installments: 1,
            created_by: membership_id,
            audit_user_id: actor_id,
        },
    )
    .await?;
    store_title_description(tx, firm_id, title_id, due_on).await?;
    Ok(title_id)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn record_transition(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    event_id: i64,
    from: Option<&str>,
    to: &str,
    date: &str,
    evidence: Option<&str>,
    membership_id: i64,
) -> laravel::Result<()> {
    let encrypted = evidence
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(crypt::encrypt_string)
        .transpose()?;
    tx.query("INSERT INTO case_fee_event_transitions(firm_id,event_id,from_stage,to_stage,transitioned_on,evidence_reference_encrypted,actor_membership_id)
        VALUES($1,$2,$3,$4,$5::date,$6,$7)").bind(firm_id).bind(event_id).bind(from).bind(to).bind(date).bind(encrypted).bind(membership_id).insert().await?;
    Ok(())
}
