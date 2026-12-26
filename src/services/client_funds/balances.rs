use super::*;

/// Per-client subledger used by finance pages and the bookkeeping export (#50).
pub async fn client_fund_balances(firm_id: i64) -> laravel::Result<Vec<ClientFundBalance>> {
    db::query!(
        "SELECT c.id AS contact_id,c.name AS client_name,
            (COALESCE(sum(CASE WHEN rr.receipt_id IS NULL THEN r.gross_cents ELSE 0 END),0)-COALESCE(sum(x.consumed_cents),0))::text AS balance_cents,
            count(DISTINCT r.id) FILTER (WHERE rr.receipt_id IS NULL)::bigint AS receipt_count
         FROM contacts c LEFT JOIN client_fund_receipts r ON r.firm_id=c.firm_id AND r.contact_id=c.id
         LEFT JOIN client_fund_receipt_reversals rr ON rr.firm_id=r.firm_id AND rr.receipt_id=r.id
         LEFT JOIN LATERAL (SELECT sum(i.gross_cents) AS consumed_cents FROM client_fund_statement_items i
            JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
            WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id
              AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)) x ON TRUE
         WHERE c.firm_id={firm_id} AND c.contact_type='client' GROUP BY c.id,c.name
         HAVING COALESCE(sum(CASE WHEN rr.receipt_id IS NULL THEN r.gross_cents ELSE 0 END),0)-COALESCE(sum(x.consumed_cents),0) <> 0 ORDER BY c.name,c.id"
    )
    .select_as::<ClientFundBalance>()
    .await
}

pub async fn open_fee_retention_titles(firm_id: i64) -> laravel::Result<Vec<FeeRetentionTitleChoice>> {
    db::query!("SELECT t.id,l.contact_id,l.legal_case_id,
        (t.amount_cents-COALESCE((SELECT sum(s.principal_cents) FROM finance_title_settlements s
            WHERE s.firm_id=t.firm_id AND s.title_id=t.id AND s.reversed_by_entry_id IS NULL),0))::text AS outstanding_cents
        FROM finance_titles t JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
        WHERE t.firm_id={firm_id} AND t.kind='receber' AND t.status IN ('aberto','parcial')
          AND (EXISTS(SELECT 1 FROM invoices i WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.status='emitida')
               OR EXISTS(SELECT 1 FROM case_fee_event_titles ft WHERE ft.firm_id=t.firm_id AND ft.finance_title_id=t.id))
        ORDER BY t.id")
        .select_as::<FeeRetentionTitleChoice>().await
}

/// Each open title of an invoice with each case that the invoice has: the title itself names no case.
pub async fn cases_of_invoiced_titles(firm_id: i64) -> laravel::Result<Vec<(i64, i64)>> {
    db::query!(
        "SELECT DISTINCT t.id, billed.case_id
         FROM finance_titles t
         JOIN invoices i ON i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.status='emitida'
         JOIN invoice_items ii ON ii.firm_id=i.firm_id AND ii.invoice_id=i.id
         LEFT JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
         LEFT JOIN case_expenses ce ON ce.firm_id=ii.firm_id AND ce.id=ii.case_expense_id
         CROSS JOIN LATERAL (VALUES (te.legal_case_id),(ce.legal_case_id),(ii.fee_case_id)) billed(case_id)
         WHERE t.firm_id={firm_id} AND t.kind='receber' AND t.status IN ('aberto','parcial')
           AND billed.case_id IS NOT NULL
         ORDER BY t.id, billed.case_id"
    )
    .select_as::<(i64, i64)>()
    .await
}

/// Current open liability grouped by client and linked case. Reversed receipts and statements do not contribute.
pub async fn client_fund_subledger(firm_id: i64) -> laravel::Result<Vec<ClientFundSubledgerBalance>> {
    db::query!(
        "SELECT c.id AS contact_id,c.name AS client_name,r.legal_case_id,COALESCE(lc.is_sealed,false) AS sealed,
            CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END AS case_reference,
            count(DISTINCT r.id) FILTER (WHERE rr.receipt_id IS NULL AND r.gross_cents-COALESCE(x.consumed_cents,0)>0)::bigint AS receipt_count,
            sum(CASE WHEN rr.receipt_id IS NULL THEN r.gross_cents-COALESCE(x.consumed_cents,0) ELSE 0 END)::text AS balance_cents
         FROM client_fund_receipts r
         JOIN contacts c ON c.firm_id=r.firm_id AND c.id=r.contact_id
         LEFT JOIN legal_cases lc ON lc.firm_id=r.firm_id AND lc.id=r.legal_case_id
         LEFT JOIN client_fund_receipt_reversals rr ON rr.firm_id=r.firm_id AND rr.receipt_id=r.id
         LEFT JOIN LATERAL (
            SELECT sum(i.gross_cents) AS consumed_cents FROM client_fund_statement_items i
            JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
            WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id
              AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)
         ) x ON TRUE
         WHERE r.firm_id={firm_id}
         GROUP BY c.id,c.name,r.legal_case_id,lc.is_sealed,lc.case_number,lc.title
         HAVING sum(CASE WHEN rr.receipt_id IS NULL THEN r.gross_cents-COALESCE(x.consumed_cents,0) ELSE 0 END)<>0
         ORDER BY c.name,c.id,r.legal_case_id"
    )
    .select_as::<ClientFundSubledgerBalance>()
    .await
}

// Keep the authorization's individually auditable fields explicit at this boundary.
#[allow(clippy::too_many_arguments)]
pub async fn create_fee_authorization(
    firm_id: i64,
    contact_id: i64,
    legal_case_id: Option<i64>,
    kind: &str,
    document_reference: &str,
    clause: Option<&str>,
    signed_on: Option<&str>,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    let clause = clause.map(str::trim);
    if document_reference.trim().is_empty()
        || document_reference.chars().count() > 160
        || !matches!(kind, "clausula_contratual" | "autorizacao_especial")
        || (kind == "clausula_contratual"
            && clause.is_none_or(|text| text.is_empty() || text.chars().count() > 500 || signed_on.is_some()))
        || (kind == "autorizacao_especial"
            && (clause.is_some() || signed_on.and_then(|d| d.parse::<Date>().ok()).is_none()))
    {
        return Err(field_error(
            "authorization",
            "Confira a autorização e os dados do documento.",
        ));
    }
    let encrypted = clause.map(crypt::encrypt_string).transpose()?;
    let encrypted_reference = crypt::encrypt_string(document_reference.trim())?;
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        ensure_client(tx, firm_id, contact_id).await?;
        if let Some(case_id) = legal_case_id {
            ensure_case_client(tx, firm_id, case_id, contact_id).await?;
        }
        let id = tx.query("INSERT INTO fee_retention_authorizations(firm_id,contact_id,legal_case_id,kind,document_reference_encrypted,clause_encrypted,signed_on,created_by) VALUES($1,$2,$3,$4,$5,$6,$7::date,$8) RETURNING id")
            .bind(firm_id).bind(contact_id).bind(legal_case_id).bind(kind).bind(encrypted_reference).bind(encrypted).bind(signed_on).bind(created_by)
            .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
        audit(tx,firm_id,audit_user_id,"finance.client_fund.authorization.created","FeeRetentionAuthorization",id,json!({"kind":kind})).await?;
        Ok(id)
    }).await
}

pub async fn revoke_fee_authorization(firm_id: i64, id: i64, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm(tx,firm_id).await?;
        let kind = tx.query("SELECT kind FROM fee_retention_authorizations WHERE firm_id=$1 AND id=$2 AND revoked_at IS NULL FOR UPDATE")
            .bind(firm_id).bind(id).scalar::<String>().await?.ok_or_else(|| laravel::abort(404))?;
        tx.query("UPDATE fee_retention_authorizations SET revoked_at=now() WHERE firm_id=$1 AND id=$2").bind(firm_id).bind(id).update().await?;
        audit(tx,firm_id,audit_user_id,"finance.client_fund.authorization.revoked","FeeRetentionAuthorization",id,json!({"kind":kind})).await?;
        Ok(())
    }).await
}

pub async fn fee_authorizations(firm_id: i64) -> laravel::Result<Vec<FeeAuthorizationRow>> {
    #[derive(FromRow)]
    struct StoredAuthorization {
        id: i64,
        contact_id: i64,
        client_name: String,
        legal_case_id: Option<i64>,
        kind: String,
        document_reference: LenientEncrypted<String>,
        clause: LenientEncrypted<String>,
        signed_on: Option<String>,
        revoked_at: Option<String>,
    }
    db::query!("SELECT a.id,a.contact_id,c.name AS client_name,a.legal_case_id,a.kind,a.document_reference_encrypted AS document_reference,a.clause_encrypted AS clause,a.signed_on::text AS signed_on,a.revoked_at::text AS revoked_at
        FROM fee_retention_authorizations a JOIN contacts c ON c.firm_id=a.firm_id AND c.id=a.contact_id WHERE a.firm_id={firm_id} ORDER BY a.created_at DESC,a.id DESC")
        .select_as::<StoredAuthorization>().await?.into_iter().map(|row| Ok(FeeAuthorizationRow {
            id:row.id,contact_id:row.contact_id,client_name:row.client_name,legal_case_id:row.legal_case_id,
            kind:row.kind,document_reference:shown(&row.document_reference,queries::AUTHORIZATIONS,row.id),
            clause:row.clause.shown(queries::AUTHORIZATIONS,row.id),signed_on:row.signed_on,revoked:row.revoked_at.is_some(),
        })).collect()
}
