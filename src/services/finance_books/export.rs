use laravel::db::{self, FromRow};
use serde_json::json;

use super::*;
use crate::models::LegalCase;
use crate::services::finance;
use crate::support::lenient_encrypted::{LenientEncrypted, exported};

#[derive(FromRow)]
struct ExportLedgerRow {
    id: i64,
    account_id: i64,
    reverses_entry_id: Option<i64>,
    occurred_on: String,
    competence_month: String,
    direction: String,
    amount_cents: i64,
    category: String,
    case_reference: Option<String>,
    sealed: bool,
    case_id: Option<i64>,
    description: LenientEncrypted<String>,
}

#[derive(FromRow)]
struct ExportTitleRow {
    id: i64,
    kind: String,
    category: String,
    document_number: Option<String>,
    issued_on: String,
    due_on: String,
    competence_month: String,
    amount_cents: i64,
    paid_cents: i64,
    status: String,
    sealed: bool,
    case_id: Option<i64>,
    description: LenientEncrypted<String>,
}

const RESTRICTED_LABEL: &str = "Processo restrito";
const LEDGER_HEADER: &str = "id,conta_id,estorna_lancamento_id,data_movimento,competencia,direcao,valor_centavos,categoria,processo,descricao\r\n";
const ACCOUNTS_HEADER: &str = "id,tipo,nome,aberta_em,saldo_inicial_centavos,saldo_atual_centavos,ativa,entradas_periodo_centavos,saidas_periodo_centavos\r\n";
const CATEGORIES_HEADER: &str = "id,codigo,nome,natureza,ativa\r\n";
const TITLES_HEADER: &str = "id,tipo,categoria,numero_documento,emissao,vencimento,competencia,valor_centavos,liquidado_centavos,status,descricao\r\n";
const SETTLEMENTS_HEADER: &str = "id,titulo_id,entrada_livro_id,data_pagamento,principal_centavos,acrescimo_centavos,desconto_centavos,estornada,data_pagamento_provedor\r\n";
const INVOICES_HEADER: &str = "id,numero,status,cliente,emissao,competencia,bruto_centavos,irrf_centavos,csll_centavos,csrf_centavos,iss_centavos,liquido_centavos,tributos_federais_retidos_digitados_centavos\r\n";
const EXPENSES_HEADER: &str = "id,data,categoria,valor_centavos,status,referencia_comprovantes\r\n";
const BUDGET_HEADER: &str =
    "ano,base_reconhecimento,categoria,mes,planejado_centavos,realizado_centavos,variacao_centavos,variacao_bps\r\n";
const THIRD_PARTY_HEADER: &str = "natureza,categoria,cliente,processo,recebimentos_abertos,saldo_centavos\r\n";

pub async fn accountant_csv(
    firm_id: i64,
    user_id: i64,
    kind: &str,
    from: &str,
    until: &str,
) -> laravel::Result<String> {
    match kind {
        "ledger" => ledger_csv(firm_id, user_id, from, until).await,
        "accounts" => accounts_csv(firm_id, from, until).await,
        "categories" => categories_csv(firm_id).await,
        "titles" => titles_csv(firm_id, user_id, from, until).await,
        "settlements" => settlements_csv(firm_id, from, until).await,
        "invoices" | "withholding" => invoices_csv(firm_id, kind, from, until).await,
        "expenses" => expenses_csv(firm_id, from, until).await,
        "budget_actual" => budget_actual_csv(firm_id, from, until).await,
        "third_party_subledger" => third_party_subledger_csv(firm_id, user_id).await,
        "readme" => Ok("Exportação contábil ActaZ\r\n\r\nFormato: CSV UTF-8, separador vírgula e final de linha CRLF. Valores monetários são inteiros em centavos de BRL, sem separadores decimais. Datas usam ISO 8601 (AAAA-MM-DD); competências usam AAAA-MM. Campos textuais usam escape CSV e apóstrofo inicial para proteção contra fórmulas. Arquivos representam somente o período escolhido, exceto saldos iniciais e atuais das contas.\r\n\r\nledger.csv: id,conta_id,estorna_lancamento_id,data_movimento,competencia,direcao,valor_centavos,categoria,processo,descricao. Traz também lançamentos com data depois do dia da exportação, que ainda são previsão.\r\naccounts.csv: id,tipo,nome,aberta_em,saldo_inicial_centavos,saldo_atual_centavos,ativa,entradas_periodo_centavos,saidas_periodo_centavos. saldo_atual = saldo_inicial + entradas - saídas até o dia da exportação; lançamentos com data futura ainda não entram; os campos de período conciliam as linhas de ledger.csv pela conta.\r\ncategories.csv: id,codigo,nome,natureza,ativa.\r\ntitles.csv: id,tipo,categoria,numero_documento,emissao,vencimento,competencia,valor_centavos,liquidado_centavos,status,descricao.\r\nsettlements.csv: id,titulo_id,entrada_livro_id,data_pagamento,principal_centavos,acrescimo_centavos,desconto_centavos,estornada,data_pagamento_provedor. data_pagamento é o dia do lançamento no livro; data_pagamento_provedor só vem preenchida quando o mês do pagamento já estava fechado, e traz o dia real informado pelo provedor de cobrança.\r\ninvoices.csv e withholding.csv: id,numero,status,cliente,emissao,competencia,bruto_centavos,irrf_centavos,csll_centavos,csrf_centavos,iss_centavos,liquido_centavos,tributos_federais_retidos_digitados_centavos. tributos_federais_retidos_digitados_centavos traz o valor que uma pessoa digitou no rascunho; o ActaZ não o calculou, e vazio quer dizer que ninguém digitou. O líquido já desconta esse valor. irrf_centavos fica vazio quando o valor digitado entra no lugar do IRRF. csll_centavos fica vazio quando a retenção de PIS, COFINS e CSLL não foi calculada; csrf_centavos traz os três juntos e só existe em faturas antigas. withholding.csv exclui notas canceladas e sem retenção.\r\nexpenses.csv: id,data,categoria,valor_centavos,status,referencia_comprovantes. Arquivos de comprovantes não são incluídos; exportamos somente referência e contagem.\r\nbudget_actual.csv: ano,base_reconhecimento,categoria,mes,planejado_centavos,realizado_centavos,variacao_centavos,variacao_bps. base_reconhecimento informa caixa ou competência conforme a configuração fiscal ativa. No regime de caixa, realizado_centavos vai até o dia da exportação.\r\nthird_party_subledger.csv: natureza,categoria,cliente,processo,recebimentos_abertos,saldo_centavos. Representa o saldo atual da obrigação em passivo_terceiros, independentemente do período selecionado; não é receita nem integra o Carnê-Leão.\r\nDescrições vinculadas a processos sigilosos são substituídas por Processo restrito.\r\n".to_owned()),
        _ => Err(laravel::abort(404)),
    }
}

async fn ledger_csv(firm_id: i64, user_id: i64, from: &str, until: &str) -> laravel::Result<String> {
    let mut csv = String::from(LEDGER_HEADER);
    let rows = db::query!(
        "SELECT e.id,e.account_id,e.reverses_entry_id,e.occurred_on::text AS occurred_on,e.competence_month::text AS competence_month,e.direction,e.amount_cents,
                  c.name AS category,COALESCE(CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END,'') AS case_reference,
                  COALESCE(lc.is_sealed,false) AS sealed,lc.id AS case_id,e.description
                 FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
                 LEFT JOIN finance_entry_links l ON l.firm_id=e.firm_id AND l.entry_id=COALESCE(e.reverses_entry_id,e.id)
                 LEFT JOIN legal_cases lc ON lc.firm_id=l.firm_id AND lc.id=l.legal_case_id
                 WHERE e.firm_id={firm_id} AND e.occurred_on >= ({from}||'-01')::date
                   AND e.occurred_on < (({until}||'-01')::date+interval '1 month') ORDER BY e.occurred_on,e.id"
    )
    .select_as::<ExportLedgerRow>()
    .await?;
    for row in rows {
        let visible = LegalCase::can_view_id(user_id, firm_id, row.case_id).await?;
        csv.push_str(&ledger_line(row, visible));
    }
    Ok(csv)
}

fn ledger_line(row: ExportLedgerRow, visible: bool) -> String {
    let restricted = row.sealed || !visible;
    let description = if restricted {
        RESTRICTED_LABEL
    } else {
        &exported(&row.description, "finance_entries", row.id)
    };
    let case_reference = if restricted {
        RESTRICTED_LABEL.to_owned()
    } else {
        row.case_reference.unwrap_or_default()
    };
    format!(
        "{},{},{},{},{},{},{},{},{},{}\r\n",
        row.id,
        row.account_id,
        row.reverses_entry_id.map(|id| id.to_string()).unwrap_or_default(),
        row.occurred_on,
        row.competence_month,
        csv_text(&row.direction),
        row.amount_cents,
        csv_text(&row.category),
        csv_text(&case_reference),
        csv_text(description)
    )
}

async fn accounts_csv(firm_id: i64, from: &str, until: &str) -> laravel::Result<String> {
    let today = finance::today()?;
    let mut csv = String::from(ACCOUNTS_HEADER);
    let rows = db::query!("SELECT a.id,a.kind,a.name,a.opened_on::text,a.opening_balance_cents,
                (a.opening_balance_cents+COALESCE(sum(CASE e.direction WHEN 'entrada' THEN e.amount_cents ELSE -e.amount_cents END) FILTER (WHERE e.occurred_on<={today}::date),0))::bigint AS balance_cents,a.active,
                COALESCE(sum(e.amount_cents) FILTER (WHERE e.direction='entrada' AND e.occurred_on >= ({from}||'-01')::date AND e.occurred_on < (({until}||'-01')::date+interval '1 month')),0)::bigint AS period_inflows,
                COALESCE(sum(e.amount_cents) FILTER (WHERE e.direction='saida' AND e.occurred_on >= ({from}||'-01')::date AND e.occurred_on < (({until}||'-01')::date+interval '1 month')),0)::bigint AS period_outflows
                FROM finance_accounts a LEFT JOIN finance_entries e ON e.firm_id=a.firm_id AND e.account_id=a.id
                WHERE a.firm_id={firm_id} GROUP BY a.id ORDER BY a.id")
        .select_as::<(i64,String,String,String,i64,i64,bool,i64,i64)>().await?;
    for (id, kind, name, opened, opening, balance, active, inflows, outflows) in rows {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{}\r\n",
            id,
            csv_text(&kind),
            csv_text(&name),
            opened,
            opening,
            balance,
            active,
            inflows,
            outflows
        ));
    }
    Ok(csv)
}

async fn categories_csv(firm_id: i64) -> laravel::Result<String> {
    let mut csv = String::from(CATEGORIES_HEADER);
    let rows =
        db::query!("SELECT id,code,name,nature,active FROM finance_categories WHERE firm_id={firm_id} ORDER BY id")
            .select_as::<(i64, String, String, String, bool)>()
            .await?;
    for (id, code, name, nature, active) in rows {
        csv.push_str(&format!(
            "{},{},{},{},{}\r\n",
            id,
            csv_text(&code),
            csv_text(&name),
            csv_text(&nature),
            active
        ));
    }
    Ok(csv)
}

async fn titles_csv(firm_id: i64, user_id: i64, from: &str, until: &str) -> laravel::Result<String> {
    let mut csv = String::from(TITLES_HEADER);
    let rows = db::query!(
        "SELECT t.id,t.kind,c.name AS category,t.document_number,t.issued_on::text AS issued_on,t.due_on::text AS due_on,
                 t.competence_month::text AS competence_month,t.amount_cents,
                 COALESCE((SELECT sum(s.principal_cents) FROM finance_title_settlements s WHERE s.firm_id=t.firm_id AND s.title_id=t.id AND s.reversed_by_entry_id IS NULL),0)::bigint AS paid_cents,
                 t.status,COALESCE(lc.is_sealed,false) AS sealed,lc.id AS case_id,t.description
                 FROM finance_titles t JOIN finance_categories c ON c.firm_id=t.firm_id AND c.id=t.category_id
                 LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
                 LEFT JOIN legal_cases lc ON lc.firm_id=l.firm_id AND lc.id=l.legal_case_id
                 WHERE t.firm_id={firm_id} AND t.issued_on >= ({from}||'-01')::date AND t.issued_on < (({until}||'-01')::date+interval '1 month')
                 ORDER BY t.issued_on,t.id"
    )
    .select_as::<ExportTitleRow>()
    .await?;
    for row in rows {
        let visible = LegalCase::can_view_id(user_id, firm_id, row.case_id).await?;
        let restricted = row.sealed || !visible;
        csv.push_str(&title_line(&row, restricted));
    }
    Ok(csv)
}

/// One titles.csv line; sealed or inaccessible cases hide the description and document number.
fn title_line(row: &ExportTitleRow, restricted: bool) -> String {
    let description = if restricted {
        RESTRICTED_LABEL
    } else {
        &exported(&row.description, "finance_titles", row.id)
    };
    let document_number = if restricted {
        ""
    } else {
        row.document_number.as_deref().unwrap_or("")
    };
    format!(
        "{},{},{},{},{},{},{},{},{},{},{}\r\n",
        row.id,
        csv_text(&row.kind),
        csv_text(&row.category),
        csv_text(document_number),
        row.issued_on,
        row.due_on,
        row.competence_month,
        row.amount_cents,
        row.paid_cents,
        csv_text(&row.status),
        csv_text(description)
    )
}

async fn settlements_csv(firm_id: i64, from: &str, until: &str) -> laravel::Result<String> {
    let mut csv = String::from(SETTLEMENTS_HEADER);
    let rows = db::query!(
        "SELECT s.id,s.title_id,s.entry_id,s.paid_on::text AS paid_on,s.principal_cents,s.acrescimo_cents,s.desconto_cents,s.reversed_by_entry_id IS NOT NULL,cs.provider_paid_on::text
                 FROM finance_title_settlements s
                 LEFT JOIN finance_charge_settlements cs ON cs.firm_id=s.firm_id AND cs.entry_id=s.entry_id AND cs.kind='receipt'
                 WHERE s.firm_id={firm_id} AND s.paid_on >= ({from}||'-01')::date
                   AND s.paid_on < (({until}||'-01')::date+interval '1 month') ORDER BY s.paid_on,s.id"
    )
    .select_as::<(i64,i64,i64,String,i64,i64,i64,bool,Option<String>)>()
    .await?;
    for r in rows {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{}\r\n",
            r.0,
            r.1,
            r.2,
            r.3,
            r.4,
            r.5,
            r.6,
            r.7,
            r.8.unwrap_or_default()
        ));
    }
    Ok(csv)
}

async fn invoices_csv(firm_id: i64, kind: &str, from: &str, until: &str) -> laravel::Result<String> {
    let mut csv = String::from(INVOICES_HEADER);
    let withholding_only = kind == "withholding";
    let optional = |cents: Option<i64>| cents.map(|cents| cents.to_string()).unwrap_or_default();
    let rows = db::query!(
        "SELECT i.id,COALESCE(i.invoice_number,''),i.status,c.name,i.issued_on::text AS issued_on,i.competence_month::text AS competence,
                 i.gross_cents,CASE WHEN i.irrf_calculated THEN i.irrf_cents END,CASE WHEN i.contributions_calculated THEN i.csll_cents END,i.csrf_cents,i.iss_cents,i.net_cents,i.typed_withheld_cents FROM invoices i
                 JOIN contacts c ON c.firm_id=i.firm_id AND c.id=i.client_contact_id
                 WHERE i.firm_id={firm_id} AND i.status IN ('emitida','cancelada') AND i.issued_on >= ({from}||'-01')::date
                  AND i.issued_on < (({until}||'-01')::date+interval '1 month')
                  AND (NOT {withholding_only} OR (i.status='emitida' AND (i.irrf_cents+i.csll_cents+i.csrf_cents+i.iss_cents>0 OR NOT i.contributions_calculated))) ORDER BY i.issued_on,i.id"
    )
    .select_as::<(i64,String,String,String,Option<String>,String,i64,Option<i64>,Option<i64>,i64,i64,i64,Option<i64>)>()
    .await?;
    for r in rows {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{}\r\n",
            r.0,
            csv_text(&r.1),
            csv_text(&r.2),
            csv_text(&r.3),
            r.4.unwrap_or_default(),
            r.5,
            r.6,
            optional(r.7),
            optional(r.8),
            r.9,
            r.10,
            r.11,
            optional(r.12)
        ));
    }
    Ok(csv)
}

async fn expenses_csv(firm_id: i64, from: &str, until: &str) -> laravel::Result<String> {
    let mut csv = String::from(EXPENSES_HEADER);
    let rows = db::query!(
        "SELECT e.id,e.incurred_on::text AS incurred_on,c.name,e.amount_cents,e.status,
                   count(r.id)::bigint AS receipt_count FROM case_expenses e
                 JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
                 LEFT JOIN case_expense_receipts r ON r.firm_id=e.firm_id AND r.expense_id=e.id
                 WHERE e.firm_id={firm_id} AND e.incurred_on >= ({from}||'-01')::date
                  AND e.incurred_on < (({until}||'-01')::date+interval '1 month') GROUP BY e.id,c.name ORDER BY e.incurred_on,e.id"
    )
    .select_as::<(i64,String,String,i64,String,i64)>()
    .await?;
    for r in rows {
        csv.push_str(&format!(
            "{},{},{},{},{},{}\r\n",
            r.0,
            r.1,
            csv_text(&r.2),
            r.3,
            csv_text(&r.4),
            csv_text(&format!("case_expense_receipts:{}", r.5))
        ));
    }
    Ok(csv)
}

async fn budget_actual_csv(firm_id: i64, from: &str, until: &str) -> laravel::Result<String> {
    let mut csv = String::from(BUDGET_HEADER);
    let first_year = from
        .get(..4)
        .and_then(|y| y.parse::<i16>().ok())
        .ok_or_else(|| laravel::abort(422))?;
    let last_year = until
        .get(..4)
        .and_then(|y| y.parse::<i16>().ok())
        .ok_or_else(|| laravel::abort(422))?;
    let recognition = db::query!("SELECT revenue_recognition FROM firms WHERE id={firm_id}")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    for year in first_year..=last_year {
        for row in budget_lines(firm_id, year).await? {
            let month = format!("{year:04}-{:02}", row.month);
            if month.as_str() >= from && month.as_str() <= until {
                csv.push_str(&format!(
                    "{year},{},{},{},{},{},{},{}\r\n",
                    csv_text(&recognition),
                    csv_text(&row.category_name),
                    row.month,
                    row.planned_cents,
                    row.actual_cents,
                    row.variance_cents,
                    row.variance_bps.unwrap_or_default()
                ));
            }
        }
    }
    Ok(csv)
}

async fn third_party_subledger_csv(firm_id: i64, user_id: i64) -> laravel::Result<String> {
    let mut csv = String::from(THIRD_PARTY_HEADER);
    for row in visible_client_fund_subledger(firm_id, user_id).await? {
        csv.push_str(&format!(
            "passivo_terceiros,valores_terceiros,{},{},{},{}\r\n",
            csv_text(&row.client_name),
            csv_text(row.case_reference.as_deref().unwrap_or("")),
            row.receipt_count,
            row.balance_cents
        ));
    }
    Ok(csv)
}

pub async fn audit_export(firm_id: i64, kind: &str, from: &str, until: &str, user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        audit_tx(
            tx,
            firm_id,
            user_id,
            "finance.accountant_export.downloaded",
            "FinanceExport",
            firm_id,
            json!({"kind":"accountant_export","file":kind,"from":from,"until":until}),
        )
        .await
    })
    .await
}

pub fn csv_text(value: &str) -> String {
    let safe = if matches!(value.chars().next(), Some('=' | '+' | '-' | '@' | '\t' | '\r')) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    format!("\"{}\"", safe.replace('"', "\"\""))
}
