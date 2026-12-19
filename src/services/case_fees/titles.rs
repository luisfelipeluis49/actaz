use super::*;

#[derive(Clone, Copy)]
pub(super) struct EventTitleSpec {
    pub(super) owner: &'static str,
    pub(super) member_id: Option<i64>,
    pub(super) category: &'static str,
    pub(super) amount_cents: i64,
}

/// Builds one title spec; `member_id` is only set for lawyer-owned titles.
fn spec(owner: &'static str, member_id: Option<i64>, category: &'static str, amount_cents: i64) -> EventTitleSpec {
    EventTitleSpec {
        owner,
        member_id,
        category,
        amount_cents,
    }
}

/// Decides which receivable titles an event opens, based on its kind and the responsible member's vínculo.
pub(super) async fn title_specs(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    kind: &str,
    amount_cents: i64,
    responsible: Option<i64>,
    as_of: &str,
) -> laravel::Result<Vec<EventTitleSpec>> {
    if kind != "sucumbencia" {
        let category = match kind {
            "contratual" => "honorarios_contratuais",
            "exito" => "honorarios_exito",
            _ => return Err(laravel::abort(422)),
        };
        return Ok(vec![spec("firm", None, category, amount_cents)]);
    }
    let Some(member_id) = responsible else {
        return Ok(vec![spec("holding", None, "sucumbencia_pendente_rateio", amount_cents)]);
    };
    match member_vinculo(tx, firm_id, member_id).await?.as_str() {
        "autonomo" => Ok(vec![spec(
            "lawyer",
            Some(member_id),
            "sucumbencia_devida_advogado",
            amount_cents,
        )]),
        "socio" => Ok(vec![spec("firm", None, "honorarios_sucumbencia", amount_cents)]),
        "empregado" | "associado" => split_specs(tx, firm_id, member_id, amount_cents, as_of).await,
        _ => Err(laravel::abort(422)),
    }
}

/// Reads the active member's vínculo (autonomo, socio, empregado or associado).
async fn member_vinculo(tx: &mut Transaction<'_>, firm_id: i64, member_id: i64) -> laravel::Result<String> {
    tx.query("SELECT vinculo FROM firm_user WHERE firm_id=$1 AND id=$2 AND active FOR SHARE")
        .bind(firm_id)
        .bind(member_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// Splits a sucumbência between firm and employed/associated lawyer using the agreement valid on `as_of`.
async fn split_specs(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    member_id: i64,
    amount_cents: i64,
    as_of: &str,
) -> laravel::Result<Vec<EventTitleSpec>> {
    let agreement = tx.query("SELECT lawyer_bps FROM sucumbencia_split_agreements WHERE firm_id=$1 AND member_id=$2 AND valid_from<=$3::date AND (valid_until IS NULL OR valid_until>=$3::date) ORDER BY valid_from DESC,id DESC LIMIT 1")
        .bind(firm_id).bind(member_id).bind(as_of).scalar::<i32>().await?;
    let Some(lawyer_bps) = agreement else {
        return Ok(vec![spec(
            "holding",
            Some(member_id),
            "sucumbencia_pendente_rateio",
            amount_cents,
        )]);
    };
    let lawyer_amount = ((i128::from(amount_cents) * i128::from(lawyer_bps)) / 10000) as i64;
    let firm_amount = amount_cents - lawyer_amount;
    if lawyer_amount <= 0 || firm_amount <= 0 {
        return Err(field_error(
            "amount_brl",
            "O valor é insuficiente para criar os dois títulos do rateio.",
        ));
    }
    Ok(vec![
        spec("firm", None, "honorarios_sucumbencia", firm_amount),
        spec("lawyer", Some(member_id), "sucumbencia_devida_advogado", lawyer_amount),
    ])
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn create_event_receivable_title(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    event_id: i64,
    case_id: i64,
    spec: EventTitleSpec,
    contact_id: Option<i64>,
    due_on: &str,
    membership_id: i64,
    actor_id: i64,
    supersedes_id: Option<i64>,
) -> laravel::Result<i64> {
    let category_id = receivable_category_id(tx, firm_id, spec.category).await?;
    let title_id = create_placeholder_title(
        tx,
        firm_id,
        case_id,
        category_id,
        contact_id,
        due_on,
        spec.amount_cents,
        membership_id,
        actor_id,
    )
    .await?;
    tx.query("INSERT INTO case_fee_event_titles(firm_id,event_id,finance_title_id,owner_kind,member_id,category_code,amount_cents,supersedes_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8)")
        .bind(firm_id).bind(event_id).bind(title_id).bind(spec.owner).bind(spec.member_id).bind(spec.category).bind(spec.amount_cents).bind(supersedes_id).insert().await?;
    Ok(title_id)
}

/// Finds the active finance category for a title; third-party sucumbência shares are liabilities.
async fn receivable_category_id(tx: &mut Transaction<'_>, firm_id: i64, category: &str) -> laravel::Result<i64> {
    let nature = if matches!(category, "sucumbencia_devida_advogado" | "sucumbencia_pendente_rateio") {
        "passivo_terceiros"
    } else {
        "receita"
    };
    tx.query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code=$2 AND active AND nature=$3")
        .bind(firm_id)
        .bind(category)
        .bind(nature)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(422))
}

/// Creates the finance title with a placeholder description, then stores the final one naming the title id.
#[allow(clippy::too_many_arguments)]
async fn create_placeholder_title(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    case_id: i64,
    category_id: i64,
    contact_id: Option<i64>,
    due_on: &str,
    amount_cents: i64,
    membership_id: i64,
    actor_id: i64,
) -> laravel::Result<i64> {
    let competence = format!("{}-01", &due_on[..7]);
    let placeholder = placeholder_description(due_on);
    let title_id = finance::create_title_in_transaction(
        tx,
        firm_id,
        NewTitle {
            kind: "receber",
            category_id,
            default_account_id: None,
            contact_id,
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

/// Placeholder description used until the finance title id is known.
pub(super) fn placeholder_description(due_on: &str) -> String {
    format!(
        "Honorários advocatícios — Processo/Título nº 0 — Ref. {}/{}",
        &due_on[5..7],
        &due_on[..4]
    )
}

/// Replaces the placeholder description with the encrypted one that names the title id.
pub(super) async fn store_title_description(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    due_on: &str,
) -> laravel::Result<()> {
    let description = crypt::encrypt_string(&format!(
        "Honorários advocatícios — Processo/Título nº {title_id} — Ref. {}/{}",
        &due_on[5..7],
        &due_on[..4]
    ))?;
    tx.query("UPDATE finance_titles SET description=$1 WHERE firm_id=$2 AND id=$3")
        .bind(description)
        .bind(firm_id)
        .bind(title_id)
        .update()
        .await?;
    Ok(())
}

pub(super) async fn current_event_title_ids(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    event_id: i64,
) -> laravel::Result<Vec<i64>> {
    let rows = tx.query("SELECT ft.finance_title_id FROM case_fee_event_titles ft JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
        WHERE ft.firm_id=$1 AND ft.event_id=$2 AND t.status<>'cancelado'
        AND NOT EXISTS(SELECT 1 FROM case_fee_event_titles child WHERE child.firm_id=ft.firm_id AND child.supersedes_id=ft.id)
        ORDER BY ft.id FOR UPDATE OF ft,t")
        .bind(firm_id).bind(event_id).select_as::<(i64,)>().await?;
    Ok(rows.into_iter().map(|row| row.0).collect())
}
