use super::*;

/// The first two and fifth business days after client money clears (rule 6).
pub fn pass_on_deadline(cleared_on: Date) -> PassOnDeadline {
    PassOnDeadline {
        warning_on: add_national_business_days(cleared_on, 2),
        critical_on: add_national_business_days(cleared_on, 5),
    }
}

pub fn national_business_day(date: Date) -> bool {
    !matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday)
        && !NationalCalendar
            .non_working_reason(&CourtRef::unknown(), date)
            .is_some_and(|reason| reason.kind == NonWorkingKind::Holiday)
}

pub(super) fn add_national_business_days(mut date: Date, count: u8) -> Date {
    let mut added = 0;
    while added < count {
        date = date
            .checked_add(1.day())
            .expect("pass-on date stays within the calendar");
        if national_business_day(date) {
            added += 1;
        }
    }
    date
}

pub async fn create_receipt(firm_id: i64, input: NewReceipt<'_>) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        create_receipt_tx(tx, firm_id, input).await
    })
    .await
}

async fn post_receipt_entry_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewReceipt<'_>,
    category_id: i64,
) -> laravel::Result<i64> {
    let entry = finance::NewEntry {
        account_id: input.account_id,
        category_id,
        amount_cents: input.gross_cents,
        direction: "entrada",
        occurred_on: input.cleared_on,
        competence_month: &format!("{}-01", &input.cleared_on[..7]),
        description: "Recebimento de valores de terceiros",
        contact_id: Some(input.contact_id),
        legal_case_id: input.legal_case_id,
        created_by: input.created_by,
        audit_user_id: input.audit_user_id,
    };
    finance::create_entry_tx(tx, firm_id, entry).await
}

/// The contact must be a client, and the case (if any) must be that client's.
async fn ensure_receipt_parties_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewReceipt<'_>,
) -> laravel::Result<()> {
    let client_type = tx
        .query("SELECT contact_type FROM contacts WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(input.contact_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if client_type != "client" {
        return Err(field_error("contact_id", "Selecione um cliente ativo."));
    }
    let Some(case_id) = input.legal_case_id else {
        return Ok(());
    };
    let case_contact = tx
        .query("SELECT contact_id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(case_id)
        .scalar::<Option<i64>>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if case_contact != Some(input.contact_id) {
        return Err(field_error(
            "legal_case_id",
            "O processo deve pertencer ao cliente selecionado.",
        ));
    }
    Ok(())
}

async fn third_party_category_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<i64> {
    tx.query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code='valores_terceiros' AND nature='passivo_terceiros' AND active FOR SHARE")
        .bind(firm_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

pub(crate) async fn create_receipt_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: NewReceipt<'_>,
) -> laravel::Result<i64> {
    validate_receipt(&input)?;
    let description = crypt::encrypt_string(input.description.trim())?;
    ensure_receipt_parties_tx(tx, firm_id, &input).await?;
    let date = ("cleared_on", input.cleared_on);
    finance::ensure_open_for_client_money_tx(tx, firm_id, date, "na descrição").await?;
    let category_id = third_party_category_tx(tx, firm_id).await?;
    let entry_id = post_receipt_entry_tx(tx, firm_id, &input, category_id).await?;
    let id = tx
        .query("INSERT INTO client_fund_receipts(firm_id,contact_id,legal_case_id,origin,gross_cents,cleared_on,description_encrypted,account_id,entry_id,created_by) VALUES($1,$2,$3,$4,$5,$6::date,$7,$8,$9,$10) RETURNING id")
        .bind(firm_id)
        .bind(input.contact_id)
        .bind(input.legal_case_id)
        .bind(input.origin)
        .bind(input.gross_cents)
        .bind(input.cleared_on)
        .bind(description)
        .bind(input.account_id)
        .bind(entry_id)
        .bind(input.created_by)
        .insert_returning_id()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    let metadata = json!({"kind":input.origin});
    audit(
        tx,
        firm_id,
        input.audit_user_id,
        "finance.client_fund.received",
        "ClientFundReceipt",
        id,
        metadata,
    )
    .await?;
    Ok(id)
}

pub async fn receipts(firm_id: i64) -> laravel::Result<Vec<ClientFundReceipt>> {
    db::query!(
        "SELECT r.id,r.contact_id,c.name AS client_name,r.legal_case_id,
            CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE lc.case_number END AS case_reference,
            r.origin,r.gross_cents::text AS gross_cents,
            CASE WHEN EXISTS(SELECT 1 FROM client_fund_receipt_reversals rr WHERE rr.firm_id=r.firm_id AND rr.receipt_id=r.id) THEN '0'
              ELSE (r.gross_cents-COALESCE((SELECT sum(i.gross_cents) FROM client_fund_statement_items i
                JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
                WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id
                  AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)),0))::text END AS balance_cents,
            r.cleared_on::text AS cleared_on,r.description_encrypted AS description
         FROM client_fund_receipts r JOIN contacts c ON c.firm_id=r.firm_id AND c.id=r.contact_id
         LEFT JOIN legal_cases lc ON lc.firm_id=r.firm_id AND lc.id=r.legal_case_id
         WHERE r.firm_id={firm_id} ORDER BY r.cleared_on,r.id"
    )
    .select_as::<StoredReceipt>()
    .await?
    .into_iter()
    .map(receipt_view)
    .collect::<laravel::Result<Vec<_>>>()
}

fn receipt_view(row: StoredReceipt) -> laravel::Result<ClientFundReceipt> {
    let date = row.cleared_on.parse::<Date>().map_err(|_| laravel::abort(500))?;
    let deadline = pass_on_deadline(date);
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let balance = row.balance_cents.parse::<i64>().unwrap_or(0);
    let deadline_status = if balance == 0 {
        "repassado"
    } else if today >= deadline.critical_on {
        "critico"
    } else if today >= deadline.warning_on {
        "atencao"
    } else {
        "no_prazo"
    };
    Ok(ClientFundReceipt {
        id: row.id,
        contact_id: row.contact_id,
        client_name: row.client_name,
        legal_case_id: row.legal_case_id,
        case_reference: row.case_reference,
        origin: row.origin,
        gross_cents: row.gross_cents,
        balance_cents: row.balance_cents,
        cleared_on: row.cleared_on,
        description: shown(&row.description, "client_fund_receipts", row.id),
        warning_on: deadline.warning_on.to_string(),
        critical_on: deadline.critical_on.to_string(),
        deadline_status: deadline_status.to_owned(),
    })
}

#[derive(FromRow)]
pub(super) struct StoredReceipt {
    pub(super) id: i64,
    pub(super) contact_id: i64,
    pub(super) client_name: String,
    pub(super) legal_case_id: Option<i64>,
    pub(super) case_reference: Option<String>,
    pub(super) origin: String,
    pub(super) gross_cents: String,
    pub(super) balance_cents: String,
    pub(super) cleared_on: String,
    pub(super) description: LenientEncrypted<String>,
}

pub(super) fn validate_receipt(input: &NewReceipt<'_>) -> laravel::Result<()> {
    if input.gross_cents <= 0
        || input.cleared_on.parse::<Date>().is_err()
        || !matches!(
            input.origin,
            "levantamento" | "acordo" | "deposito" | "reembolso_parte_contraria" | "outro"
        )
        || input.description.trim().is_empty()
        || input.description.chars().count() > 240
    {
        return Err(field_error(
            "receipt",
            "Confira a origem, o valor, a data e a descrição do recebimento.",
        ));
    }
    Ok(())
}
