//! What a fee kept from the client's money stands for (#519, ADR 0099). Without a title it is on no invoice, so the
//! month or the instalment that it pays for has to leave the billing queue in another way.
use super::*;
use crate::services::fee_billing::{self, EventTarget, chosen_target_tx};
use crate::services::invoicing::case_visible_to_tx;

/// What a person answered.
#[derive(Debug, Clone, Copy)]
pub struct FeeFor<'a> {
    /// The case of the month or instalment. Not needed when it is the case of the receipts.
    pub case_id: Option<i64>,
    /// See [`EventTarget::code`].
    pub target: &'a str,
}

/// The case of the month or instalment, `None` for an amount of its own.
type Answer = (Option<i64>, EventTarget);

/// The months and instalments of one case that a kept fee can stand for.
#[derive(Debug, Clone, Serialize)]
pub struct FeeChoice {
    pub case_id: i64,
    /// The client of the case, and whoever agreed one of its fees.
    pub contact_ids: Vec<i64>,
    pub sources: Vec<fee_billing::SourceView>,
}

/// Every case of the firm with a monthly or fixed fee. The caller leaves out the cases that a person may not see.
pub async fn fee_choices(firm_id: i64) -> laravel::Result<Vec<FeeChoice>> {
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let books = fee_billing::books(firm_id).await?;
    let asked = books.into_iter().filter(|(_, book)| book.asks_events());
    let choice = |(case_id, book): (i64, fee_billing::FeeBook)| FeeChoice {
        case_id,
        contact_ids: book.clients(),
        sources: book.source_views(today),
    };
    let mut choices: Vec<FeeChoice> = asked.map(choice).collect();
    let views = choices.iter_mut().flat_map(|choice| &mut choice.sources);
    fee_billing::name_other_clients(firm_id, views.collect()).await?;
    Ok(choices)
}

/// Whose money a statement passes on.
struct Kept {
    /// Of the receipts.
    case_id: Option<i64>,
    /// The only case that the money can pay for: the agreement or the authorization is of this one. Any other
    /// authorization is for every case of the client, so money of one case can pay the fee of another.
    only_case_id: Option<i64>,
    contact_id: i64,
    fee_cents: i64,
    /// Who answers.
    user_id: i64,
}

/// Reads the answer. A client without a monthly or fixed fee has nothing to be asked about.
async fn answer_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    kept: &Kept,
    answer: Option<FeeFor<'_>>,
) -> laravel::Result<Option<Answer>> {
    let cases = asked_cases_tx(tx, firm_id, kept).await?;
    if cases.is_empty() {
        return Ok(None);
    }
    let answer = answer.ok_or_else(|| {
        field_error(
            "fee_target",
            "Diga a que mês ou parcela o honorário retido se refere, ou que é um valor à parte.",
        )
    })?;
    if EventTarget::parse(answer.target) == Some(EventTarget::Apart) {
        return Ok(Some((None, EventTarget::Apart)));
    }
    let case_id = answer.case_id.or(kept.case_id);
    let case_id = case_id.filter(|id| cases.contains(id)).ok_or_else(|| {
        field_error(
            "fee_target",
            "Este mês ou parcela não é deste cliente. Atualize a página e escolha outro.",
        )
    })?;
    let target = chosen_target_tx(tx, (firm_id, case_id), (Some(answer.target), kept.fee_cents)).await?;
    Ok(target.map(|target| (Some(case_id), target)))
}

/// The cases with a monthly or fixed fee that the money can pay for and that the person may see.
async fn asked_cases_tx(tx: &mut Transaction<'_>, firm_id: i64, kept: &Kept) -> laravel::Result<Vec<i64>> {
    let rows = tx
        .query(
            "SELECT DISTINCT a.legal_case_id FROM case_fee_agreements a
             JOIN legal_cases lc ON lc.firm_id=a.firm_id AND lc.id=a.legal_case_id
             WHERE a.firm_id=$1 AND a.fee_kind IN ('contratual_fixo','contratual_mensal')
               AND CASE WHEN $2::bigint IS NULL THEN a.legal_case_id=$4 OR $3 IN (a.client_contact_id,lc.contact_id)
                          OR EXISTS(SELECT 1 FROM case_fee_instalments owed WHERE owed.firm_id=a.firm_id AND owed.legal_case_id=a.legal_case_id
                                    AND owed.removed_at IS NULL AND owed.client_contact_id=$3)
                        ELSE a.legal_case_id=$2 END
             ORDER BY 1",
        )
        .bind(firm_id)
        .bind(kept.only_case_id)
        .bind(kept.contact_id)
        .bind(kept.case_id)
        .select_as::<(i64,)>()
        .await?;
    let mut cases = Vec::new();
    for (case_id,) in rows {
        if case_visible_to_tx(tx, firm_id, kept.user_id, case_id).await? {
            cases.push(case_id);
        }
    }
    Ok(cases)
}

impl Statement<'_> {
    /// The answer for a fee that settles no title; checked before anything is written.
    pub(super) async fn fee_answer_tx(
        &self,
        tx: &mut Transaction<'_>,
        receipts: &[ReceiptSnapshot],
        no_fee_titles: bool,
    ) -> laravel::Result<Option<Answer>> {
        if self.input.fee_cents <= 0 || !no_fee_titles {
            return Ok(None);
        }
        let kept = Kept {
            case_id: receipts[0].legal_case_id,
            only_case_id: self.only_case_tx(tx, receipts).await?,
            contact_id: receipts[0].contact_id,
            fee_cents: self.input.fee_cents,
            user_id: self.input.audit_user_id,
        };
        answer_tx(tx, self.firm_id, &kept, self.input.fee_for).await
    }

    /// See [`Kept::only_case_id`].
    async fn only_case_tx(
        &self,
        tx: &mut Transaction<'_>,
        receipts: &[ReceiptSnapshot],
    ) -> laravel::Result<Option<i64>> {
        if self.retention_agreement_id.is_some() {
            return Ok(receipts[0].legal_case_id);
        }
        let case_id = tx
            .query("SELECT legal_case_id FROM fee_retention_authorizations WHERE firm_id=$1 AND id=$2")
            .bind(self.firm_id)
            .bind(self.input.authorization_id)
            .scalar::<Option<i64>>()
            .await?;
        Ok(case_id.flatten())
    }

    pub(super) async fn store_answer_tx(
        &self,
        tx: &mut Transaction<'_>,
        statement_id: i64,
        answer: Option<Answer>,
    ) -> laravel::Result<()> {
        let Some(answer) = answer else { return Ok(()) };
        store_tx(tx, (self.firm_id, statement_id), answer, self.input.created_by).await
    }
}

async fn store_tx(
    tx: &mut Transaction<'_>,
    (firm_id, statement_id): (i64, i64),
    (case_id, target): Answer,
    membership_id: i64,
) -> laravel::Result<()> {
    let (kind, month, instalment) = target.columns();
    tx.query(
        "INSERT INTO client_fund_statement_fees(firm_id,statement_id,legal_case_id,fee_target,fee_month,
           fee_instalment_id,answered_by) VALUES($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(firm_id)
    .bind(statement_id)
    .bind(case_id)
    .bind(kind)
    .bind(month)
    .bind(instalment)
    .bind(membership_id)
    .insert()
    .await?;
    Ok(())
}

/// Answers for a statement that is already made, or changes the answer. The statement itself never changes.
pub async fn set_statement_fee(
    firm_id: i64,
    statement_id: i64,
    answer: FeeFor<'_>,
    (membership_id, user_id): (i64, i64),
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let kept = kept_fee_tx(tx, (firm_id, statement_id), user_id).await?;
        // It gives back what it holds, so it can also take the same month again.
        tx.query("DELETE FROM client_fund_statement_fees WHERE firm_id=$1 AND statement_id=$2")
            .bind(firm_id)
            .bind(statement_id)
            .delete()
            .await?;
        let answer = answer_tx(tx, firm_id, &kept, Some(answer)).await?;
        let answer = answer.ok_or_else(|| laravel::abort(404))?;
        store_tx(tx, (firm_id, statement_id), answer, membership_id).await?;
        let action = "finance.client_fund.statement.fee_target_set";
        let metadata = json!({"kind":answer.1.columns().0});
        audit(
            tx,
            firm_id,
            user_id,
            action,
            "ClientFundStatement",
            statement_id,
            metadata,
        )
        .await
    })
    .await
}

/// A statement that kept a fee without a title and was not reversed; anything else has no such question.
async fn kept_fee_tx(
    tx: &mut Transaction<'_>,
    (firm_id, statement_id): (i64, i64),
    user_id: i64,
) -> laravel::Result<Kept> {
    let row = tx
        .query(
            "SELECT s.contact_id,max(i.legal_case_id),s.fees_cents,
               CASE WHEN max(i.case_fee_agreement_id) IS NULL THEN max(basis.legal_case_id) ELSE max(i.legal_case_id) END
             FROM client_fund_statements s
             JOIN client_fund_statement_items i ON i.firm_id=s.firm_id AND i.statement_id=s.id
             LEFT JOIN fee_retention_authorizations basis ON basis.firm_id=i.firm_id AND basis.id=i.authorization_id
             WHERE s.firm_id=$1 AND s.id=$2 AND s.fees_cents>0 AND i.fee_entry_id IS NOT NULL
               AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals r
                              WHERE r.firm_id=s.firm_id AND r.statement_id=s.id)
             GROUP BY s.contact_id,s.fees_cents",
        )
        .bind(firm_id)
        .bind(statement_id)
        .select_one_as::<(i64, Option<i64>, i64, Option<i64>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(Kept {
        case_id: row.1,
        only_case_id: row.3,
        contact_id: row.0,
        fee_cents: row.2,
        user_id,
    })
}

/// The question of a statement as its page shows it.
#[derive(Debug, Serialize)]
pub struct StatementFee {
    /// Of the receipts.
    #[serde(skip)]
    pub case_id: Option<i64>,
    /// The only case that the money can pay for; `None` for every case of the client.
    #[serde(skip)]
    pub only_case_id: Option<i64>,
    #[serde(skip)]
    pub contact_id: i64,
    /// "Mês 03/2027"; `None` when nobody answered.
    pub said: Option<String>,
    /// Of the answer.
    #[serde(skip)]
    pub said_case_id: Option<i64>,
}

/// `None` for a statement without such a fee.
pub async fn statement_fee(firm_id: i64, statement_id: i64, user_id: i64) -> laravel::Result<Option<StatementFee>> {
    let kept = db::transaction(
        async |tx| match kept_fee_tx(tx, (firm_id, statement_id), user_id).await {
            Err(error) if error.status() == 404 => Ok(None),
            kept => kept.map(Some),
        },
    )
    .await?;
    let Some(kept) = kept else { return Ok(None) };
    let said = db::query!(
        "SELECT CASE f.fee_target WHEN 'mes' THEN 'Mês ' || to_char(f.fee_month,'MM/YYYY') WHEN 'nenhum' THEN 'Valor à parte'
              ELSE 'Parcela ' || part.number || ' de ' || part.total END,f.legal_case_id
         FROM client_fund_statement_fees f
         LEFT JOIN case_fee_instalments part ON part.firm_id=f.firm_id AND part.id=f.fee_instalment_id
         WHERE f.firm_id={firm_id} AND f.statement_id={statement_id}"
    )
    .select_one_as::<(String, Option<i64>)>()
    .await?;
    let (said, said_case_id) = said.map_or((None, None), |(said, case)| (Some(said), case));
    Ok(Some(StatementFee {
        case_id: kept.case_id,
        only_case_id: kept.only_case_id,
        contact_id: kept.contact_id,
        said,
        said_case_id,
    }))
}
