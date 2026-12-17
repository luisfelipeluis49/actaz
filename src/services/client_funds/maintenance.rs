use super::*;

pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.client_fund_key_rotation='on'").statement().await?;
        let receipts=tx.query("SELECT id,firm_id,description_encrypted FROM client_fund_receipts ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        let mut count=0;
        for (id,firm_id,value) in receipts {
            if value.uses_previous_key() {
                tx.query("UPDATE client_fund_receipts SET description_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;
                count+=1;
            }
        }
        let statements=tx.query("SELECT id,firm_id,tax_description_encrypted FROM client_fund_statements WHERE tax_description_encrypted IS NOT NULL ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id,firm_id,value) in statements {
            if value.uses_previous_key() {
                tx.query("UPDATE client_fund_statements SET tax_description_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;
                count+=1;
            }
        }
        let statements=tx.query("SELECT id,firm_id,proof_reference_encrypted FROM client_fund_statements ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id,firm_id,value) in statements {
            if value.uses_previous_key() {
                tx.query("UPDATE client_fund_statements SET proof_reference_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;
                count+=1;
            }
        }
        let reversals=tx.query("SELECT id,firm_id,reason_encrypted FROM client_fund_statement_reversals ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id,firm_id,value) in reversals {
            if value.uses_previous_key() {
                tx.query("UPDATE client_fund_statement_reversals SET reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;
                count+=1;
            }
        }
        let reversals=tx.query("SELECT id,firm_id,reason_encrypted FROM client_fund_receipt_reversals ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id,firm_id,value) in reversals {
            if value.uses_previous_key() {
                tx.query("UPDATE client_fund_receipt_reversals SET reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;
                count+=1;
            }
        }
        let authorizations=tx.query("SELECT id,firm_id,clause_encrypted FROM fee_retention_authorizations WHERE clause_encrypted IS NOT NULL ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id,firm_id,value) in authorizations {
            if value.uses_previous_key() {
                tx.query("UPDATE fee_retention_authorizations SET clause_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;
                count+=1;
            }
        }
        let references=tx.query("SELECT id,firm_id,document_reference_encrypted FROM fee_retention_authorizations ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id,firm_id,value) in references {
            if value.uses_previous_key() {
                tx.query("UPDATE fee_retention_authorizations SET document_reference_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;
                count+=1;
            }
        }
        let bank_details=tx.query("SELECT contact_id,firm_id,details_encrypted FROM client_fund_bank_details ORDER BY firm_id,contact_id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (contact_id,firm_id,value) in bank_details {
            if value.uses_previous_key() {
                tx.query("UPDATE client_fund_bank_details SET details_encrypted=$1 WHERE firm_id=$2 AND contact_id=$3")
                    .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(contact_id).update().await?;
                count+=1;
            }
        }
        Ok(count)
    }).await
}

pub async fn sweep_critical_tasks() -> laravel::Result<u64> {
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let candidates=db::query!("SELECT r.firm_id,r.id,r.legal_case_id,r.cleared_on::text FROM client_fund_receipts r
        WHERE NOT EXISTS(SELECT 1 FROM client_fund_receipt_reversals rr WHERE rr.firm_id=r.firm_id AND rr.receipt_id=r.id)
          AND r.gross_cents>COALESCE((SELECT sum(i.gross_cents) FROM client_fund_statement_items i JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
              WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)),0)
          AND NOT EXISTS(SELECT 1 FROM client_fund_critical_tasks t WHERE t.firm_id=r.firm_id AND t.receipt_id=r.id)
        ORDER BY r.firm_id,r.id")
        .select_as::<(i64,i64,Option<i64>,String)>().await?;
    let mut created = 0;
    for (firm_id, receipt_id, case_id, cleared_on) in candidates {
        let cleared = cleared_on.parse::<Date>().map_err(|_| laravel::abort(500))?;
        let deadline = pass_on_deadline(cleared);
        if today < deadline.critical_on {
            continue;
        }
        db::transaction(async |tx| {
            lock_firm(tx,firm_id).await?;
            let still_open=tx.query("SELECT id FROM client_fund_receipts r WHERE r.firm_id=$1 AND r.id=$2
                AND NOT EXISTS(SELECT 1 FROM client_fund_receipt_reversals rr WHERE rr.firm_id=r.firm_id AND rr.receipt_id=r.id)
                AND r.gross_cents>COALESCE((SELECT sum(i.gross_cents) FROM client_fund_statement_items i JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
                    WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)),0)
                AND NOT EXISTS(SELECT 1 FROM client_fund_critical_tasks t WHERE t.firm_id=r.firm_id AND t.receipt_id=r.id) FOR UPDATE")
                .bind(firm_id).bind(receipt_id).scalar::<i64>().await?;
            if still_open.is_none() { return Ok(false); }
            let responsible=if let Some(case_id)=case_id {
                tx.query("SELECT responsible_user_id FROM legal_cases WHERE firm_id=$1 AND id=$2")
                    .bind(firm_id).bind(case_id).scalar::<Option<i64>>().await?.flatten()
            } else { None };
            let assignee=if let Some(user_id)=responsible { Some(user_id) } else {
                tx.query("SELECT fu.user_id FROM firm_user fu JOIN profiles p ON p.id=fu.profile_id
                    WHERE fu.firm_id=$1 AND fu.active AND p.name='Administrator' ORDER BY fu.id LIMIT 1")
                    .bind(firm_id).scalar::<i64>().await?
            };
            let Some(assignee)=assignee else { return Ok(false); };
            let task_id=tx.query("INSERT INTO tasks(firm_id,legal_case_id,assignee_id,area,title,description,status,due_on,created_by_id)
                VALUES($1,$2,$3,$4,'Repasse pendente de valores de terceiros','O prazo de repasse de valores recebidos para o cliente ultrapassou cinco dias úteis.','todo',$5::date,NULL) RETURNING id")
                .bind(firm_id).bind(case_id).bind(assignee).bind(if case_id.is_some(){"law"}else{"adm"}).bind(deadline.critical_on.to_string())
                .insert_returning_id().await?.ok_or_else(||laravel::abort(500))?;
            tx.query("INSERT INTO client_fund_critical_tasks(firm_id,receipt_id,task_id) VALUES($1,$2,$3)")
                .bind(firm_id).bind(receipt_id).bind(task_id).insert().await?;
            audit(tx,firm_id,assignee,"finance.client_fund.critical_task.created","Task",task_id,json!({"kind":"pass_on_overdue","receipt_id":receipt_id})).await?;
            Ok(true)
        }).await.map(|was_created| { if was_created { created+=1; } })?;
    }
    Ok(created)
}
