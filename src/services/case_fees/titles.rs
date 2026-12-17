use super::*;

#[derive(Clone, Copy)]
pub(super) struct EventTitleSpec {
    pub(super) owner: &'static str,
    pub(super) member_id: Option<i64>,
    pub(super) category: &'static str,
    pub(super) amount_cents: i64,
}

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
        return Ok(vec![EventTitleSpec {
            owner: "firm",
            member_id: None,
            category,
            amount_cents,
        }]);
    }
    let Some(member_id) = responsible else {
        return Ok(vec![EventTitleSpec {
            owner: "holding",
            member_id: None,
            category: "sucumbencia_pendente_rateio",
            amount_cents,
        }]);
    };
    let vinculo = tx
        .query("SELECT vinculo FROM firm_user WHERE firm_id=$1 AND id=$2 AND active FOR SHARE")
        .bind(firm_id)
        .bind(member_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    match vinculo.as_str() {
        "autonomo" => Ok(vec![EventTitleSpec {
            owner: "lawyer",
            member_id: Some(member_id),
            category: "sucumbencia_devida_advogado",
            amount_cents,
        }]),
        "socio" => Ok(vec![EventTitleSpec {
            owner: "firm",
            member_id: None,
            category: "honorarios_sucumbencia",
            amount_cents,
        }]),
        "empregado" | "associado" => {
            let agreement = tx.query("SELECT lawyer_bps FROM sucumbencia_split_agreements WHERE firm_id=$1 AND member_id=$2 AND valid_from<=$3::date AND (valid_until IS NULL OR valid_until>=$3::date) ORDER BY valid_from DESC,id DESC LIMIT 1")
                .bind(firm_id).bind(member_id).bind(as_of).scalar::<i32>().await?;
            let Some(lawyer_bps) = agreement else {
                return Ok(vec![EventTitleSpec {
                    owner: "holding",
                    member_id: Some(member_id),
                    category: "sucumbencia_pendente_rateio",
                    amount_cents,
                }]);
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
                EventTitleSpec {
                    owner: "firm",
                    member_id: None,
                    category: "honorarios_sucumbencia",
                    amount_cents: firm_amount,
                },
                EventTitleSpec {
                    owner: "lawyer",
                    member_id: Some(member_id),
                    category: "sucumbencia_devida_advogado",
                    amount_cents: lawyer_amount,
                },
            ])
        }
        _ => Err(laravel::abort(422)),
    }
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
    let nature = if matches!(
        spec.category,
        "sucumbencia_devida_advogado" | "sucumbencia_pendente_rateio"
    ) {
        "passivo_terceiros"
    } else {
        "receita"
    };
    let category_id = tx
        .query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code=$2 AND active AND nature=$3")
        .bind(firm_id)
        .bind(spec.category)
        .bind(nature)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(422))?;
    let competence = format!("{}-01", &due_on[..7]);
    let placeholder = format!(
        "Honorários advocatícios — Processo/Título nº 0 — Ref. {}/{}",
        &due_on[5..7],
        &due_on[..4]
    );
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
            amount_cents: spec.amount_cents,
            installments: 1,
            created_by: membership_id,
            audit_user_id: actor_id,
        },
    )
    .await?;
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
    tx.query("INSERT INTO case_fee_event_titles(firm_id,event_id,finance_title_id,owner_kind,member_id,category_code,amount_cents,supersedes_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8)")
        .bind(firm_id).bind(event_id).bind(title_id).bind(spec.owner).bind(spec.member_id).bind(spec.category).bind(spec.amount_cents).bind(supersedes_id).insert().await?;
    Ok(title_id)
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
