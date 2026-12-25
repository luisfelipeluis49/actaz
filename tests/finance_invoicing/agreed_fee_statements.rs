//! A fee that the firm keeps from the client's money without a title stands for a month or an instalment, which then
//! leaves the queue (#519, ADR 0099).
use super::agreed_fees::{Scene, codes, planned, scene};
use super::*;
use crate::common::members::member_with_permissions;
use app::services::client_funds::{self, FeeFor};
use app::services::fee_billing::PlanInput;

const PATH: &str = "/erp/financeiro/valores-de-terceiros";

/// R$ 2.000,00 a month since January, and a firm that holds money of the client.
struct Funds {
    s: Scene,
    holding: i64,
    office: i64,
    authorization: i64,
}

async fn funds(app: &Application) -> laravel::Result<Funds> {
    let s = scene(app).await?;
    s.agree("contratual_mensal", 200_000, "2027-01-01").await?;
    let plan = PlanInput {
        first_month: Some("2027-01"),
        ..s.plan(0)
    };
    s.save(plan).await?;
    let holding = account(&s, "transitoria_terceiros").await?;
    let office = account(&s, "banco").await?;
    let authorization = authorization(&s, None).await?;
    Ok(Funds {
        s,
        holding,
        office,
        authorization,
    })
}

/// For one case, or for every case of the client.
async fn authorization(s: &Scene, case_id: Option<i64>) -> laravel::Result<i64> {
    client_funds::create_fee_authorization(
        s.firm.id,
        s.client.id,
        case_id,
        "autorizacao_especial",
        "Termo",
        None,
        Some("2027-01-05"),
        s.member,
        s.admin.id,
    )
    .await
}

async fn account(s: &Scene, kind: &str) -> laravel::Result<i64> {
    let account = finance::NewAccount {
        kind,
        name: &format!("Conta {kind}"),
        bank_code: None,
        branch: None,
        account_number: None,
        opening_balance_cents: 0,
        opened_on: "2027-01-01",
        audit_user_id: s.admin.id,
    };
    finance::create_account(s.firm.id, account).await
}

impl Funds {
    async fn receipt(&self, case_id: Option<i64>) -> laravel::Result<i64> {
        let receipt = client_funds::NewReceipt {
            contact_id: self.s.client.id,
            legal_case_id: case_id,
            origin: "acordo",
            gross_cents: 1_000_000,
            cleared_on: "2027-03-08",
            description: "Acordo",
            account_id: self.holding,
            created_by: self.s.member,
            audit_user_id: self.s.admin.id,
        };
        client_funds::create_receipt(self.s.firm.id, receipt).await
    }

    /// Keeps the fee from a new receipt, "sem título".
    async fn keep(&self, case_id: Option<i64>, fee: i64, fee_for: Option<FeeFor<'_>>) -> laravel::Result<i64> {
        let statement = client_funds::NewStatement {
            receipt_ids: &[self.receipt(case_id).await?],
            fee_cents: fee,
            fee_for,
            authorization_id: Some(self.authorization),
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: self.holding,
            firm_account_id: self.office,
            destination_account_id: self.office,
            transferred_on: "2027-03-09",
            proof_reference: "TRF-1",
            created_by: self.s.member,
            audit_user_id: self.s.admin.id,
        };
        client_funds::create_statement_confirmed_free_standing(self.s.firm.id, statement, true).await
    }

    async fn reverse(&self, statement: i64) -> laravel::Result<()> {
        let reversal = client_funds::NewReversal {
            reversed_on: "2027-03-10",
            reason: "Conta errada",
            created_by: self.s.member,
            audit_user_id: self.s.admin.id,
        };
        client_funds::reverse_statement(self.s.firm.id, statement, reversal).await
    }
}

fn is(target: &str) -> Option<FeeFor<'_>> {
    Some(FeeFor { case_id: None, target })
}

/// The firm keeps R$ 2.000,00 for March: March is paid and is not billed again.
#[laravel::test]
async fn a_kept_fee_takes_its_month_out_of_the_queue(app: Application) -> laravel::Result<()> {
    let f = funds(&app).await?;
    let own = Some(f.s.case.id);
    let error = f.keep(own, 200_000, None).await.expect_err("nobody said what it is");
    assert!(format!("{error:?}").contains("Diga a que mês"), "{error:?}");
    let march = f.keep(own, 200_000, is("mes:2027-03")).await?;
    let [january, february] = ["2027-01", "2027-02"].map(|month| f.s.month(month));
    assert_eq!(codes(&f.s.due().await?), [&january, &february]);
    assert!(f.keep(own, 200_000, is("mes:2027-03")).await.is_err(), "not twice");
    assert!(f.s.draft(&[&f.s.month("2027-03")]).await.is_err());

    // The statement is reversed, and the month is owed again.
    f.reverse(march).await?;
    assert_eq!(f.s.due().await?.len(), 3);
    f.keep(own, 200_000, is("nenhum")).await?;
    assert_eq!(f.s.due().await?.len(), 3, "an amount of its own");
    Ok(())
}

/// R$ 500,00 of a month of R$ 2.000,00: nobody bills R$ 2.500,00 for it.
#[laravel::test]
async fn a_kept_part_leaves_the_rest_to_bill(app: Application) -> laravel::Result<()> {
    let f = funds(&app).await?;
    let own = Some(f.s.case.id);
    let part = f.keep(own, 50_000, is("mes:2027-01")).await?;
    let january = f.s.month("2027-01");
    let whole = f
        .keep(own, 200_000, is("mes:2027-01"))
        .await
        .expect_err("R$ 2.500,00 for one month");
    assert!(format!("{whole:?}").contains("passa do que falta"), "{whole:?}");
    assert_eq!(f.s.due().await?[0], (january.clone(), "150000".to_owned()));
    let rows = invoicing::agreed_fees(f.s.firm.id).await?.due;
    let row = rows.iter().find(|row| row.fee == january).expect("January");
    assert!(
        row.notes[0].contains("R$ 500,00 já cobrados em 09/03/2027"),
        "{:?}",
        row.notes
    );
    let draft = f.s.draft(&[&january]).await?;
    f.reverse(part).await?;
    assert!(f.s.emit(draft).await.is_err(), "the draft has only the rest");
    Ok(())
}

#[laravel::test]
async fn a_kept_fee_can_pay_an_instalment(app: Application) -> laravel::Result<()> {
    let f = funds(&app).await?;
    f.s.agree_as("contratual_fixo", 600_000, "2027-03-01", Some(true))
        .await?;
    let plan = PlanInput {
        first_month: Some("2027-01"),
        instalments: planned(&[("2027-03-20", 600_000)]),
        ..f.s.plan(1)
    };
    f.s.save(plan).await?;
    let part = f.s.open().await?[0];
    // The money is of no case, so the answer says which one.
    let target = format!("parcela:{part}");
    assert!(f.keep(None, 600_000, is(&target)).await.is_err());
    let answer = FeeFor {
        case_id: Some(f.s.case.id),
        target: &target,
    };
    f.keep(None, 600_000, Some(answer)).await?;
    assert_eq!(f.s.due().await?.len(), 3, "only the months");
    assert_eq!(f.s.missing().await?, vec![]);
    let removed = query!("UPDATE case_fee_instalments SET removed_at=now() WHERE id={part}")
        .update()
        .await;
    assert!(removed.is_err(), "the statement charges it");
    Ok(())
}

/// The money comes from a lawsuit without a monthly fee and pays the retainer of another case of the same client.
#[laravel::test]
async fn money_of_one_case_can_pay_the_month_of_another(app: Application) -> laravel::Result<()> {
    let f = funds(&app).await?;
    let (firm, client, retainer) = (f.s.firm.id, f.s.client.id, f.s.case.id);
    let lawsuit = create!(LegalCase::factory() { firm_id: firm, contact_id: Some(client) }).await?;
    let own = Some(lawsuit.id);
    let error = f.keep(own, 200_000, None).await.expect_err("nobody said what it is");
    assert!(format!("{error:?}").contains("Diga a que mês"), "{error:?}");
    assert!(f.keep(own, 200_000, is("mes:2027-03")).await.is_err(), "of which case?");
    let march = FeeFor {
        case_id: Some(retainer),
        target: "mes:2027-03",
    };
    let kept = f.keep(own, 200_000, Some(march)).await?;
    assert_eq!(codes(&f.s.due().await?), [f.s.month("2027-01"), f.s.month("2027-02")]);

    // An old one has no answer: the months of the retainer say so, and its page asks.
    query!("DELETE FROM client_fund_statement_fees WHERE statement_id={kept}")
        .delete()
        .await?;
    assert_unanswered(&f.s).await?;
    assert_eq!(question(&app, &f, kept).await, (Value::Null, json!("mes:2027-03")));
    f.reverse(kept).await?;

    // An authorization for the lawsuit alone cannot pay the retainer, so there is nothing to ask or to mark.
    let only = Funds {
        authorization: authorization(&f.s, own).await?,
        ..f
    };
    only.keep(own, 200_000, None).await?;
    let rows = invoicing::agreed_fees(firm).await?.due;
    assert!(rows.len() == 3 && rows.iter().all(|row| row.notes.is_empty()));
    Ok(())
}

/// The question on the page of a statement: what was said, and the third choice.
async fn question(app: &Application, f: &Funds, statement: i64) -> (Value, Value) {
    let page = app
        .get(format!("{PATH}/prestacoes/{statement}"))
        .acting_as(&f.s.admin)
        .await
        .assert_ok()
        .assert_inertia();
    let said = page.prop("fee_question.said").unwrap().clone();
    (
        said,
        page.prop("fee_question.choices.0.sources.2.target")
            .unwrap_or(&Value::Null)
            .clone(),
    )
}

/// All three months have the note of the statement and stay in the queue.
async fn assert_unanswered(s: &Scene) -> laravel::Result<()> {
    let rows = invoicing::agreed_fees(s.firm.id).await?.due;
    let own: Vec<_> = rows.iter().filter(|row| row.legal_case_id == s.case.id).collect();
    assert_eq!(own.len(), 3, "it takes nothing out by itself");
    let said = own.iter().filter(|row| row.notes[0].contains("reteve R$ 2.000,00"));
    assert_eq!(said.count(), 3, "{:?}", own[0].notes);
    Ok(())
}

/// A statement from before the question was asked, with money of a case or of none.
#[laravel::test]
async fn an_old_statement_marks_the_months_until_somebody_answers(app: Application) -> laravel::Result<()> {
    let f = funds(&app).await?;
    let s = &f.s;
    for case_id in [Some(s.case.id), None] {
        let old = f.keep(case_id, 200_000, is("nenhum")).await?;
        query!("DELETE FROM client_fund_statement_fees WHERE statement_id={old}")
            .delete()
            .await?;
        assert_unanswered(s).await?;
        assert_eq!(question(&app, &f, old).await, (Value::Null, json!("mes:2027-03")));

        let put = async |target: &str| {
            app.put(format!("{PATH}/prestacoes/{old}/honorario"))
                .acting_as(&s.admin)
                .json(json!({"fee_case_id":s.case.id,"fee_target":target}))
                .await
        };
        for wrong in ["", "mes:2026-12", "parcela:999999"] {
            put(wrong).await.assert_invalid(&["fee_target"]);
        }
        put("mes:2027-03").await.assert_redirect();
        assert!(
            question(&app, &f, old)
                .await
                .0
                .as_str()
                .unwrap()
                .starts_with("Mês 03/2027")
        );
        assert_eq!(codes(&s.due().await?), [s.month("2027-01"), s.month("2027-02")]);
        put("mes:2027-03").await.assert_redirect();
        f.reverse(old).await?;
        put("mes:2027-01").await.assert_status(404);
        assert_eq!(s.due().await?.len(), 3);
    }
    Ok(())
}

#[laravel::test]
async fn the_form_asks_for_the_month_and_stores_it(app: Application) -> laravel::Result<()> {
    let f = funds(&app).await?;
    let receipt = f.receipt(Some(f.s.case.id)).await?;
    // Whoever wrote the authorization down may not release the money.
    let releases = member_with_permissions(&f.s.firm, &["finance.view", "finance.manage"]).await?;
    let post = async |target: Value| {
        let form = json!({
            "receipt_ids":[receipt],"authorization_id":f.authorization,"fee_cents":"200000","fee_case_id":null,
            "fee_target":target,"expense_ids":[],"confirm_free_standing_fee_retention":true,"tax_cents":"0",
            "holding_account_id":f.holding,"firm_account_id":f.office,"destination_account_id":f.office,
            "transferred_on":"2027-03-09","proof_reference":"TRF-2"
        });
        app.post(format!("{PATH}/prestacoes"))
            .acting_as(&releases)
            .json(form)
            .await
    };
    post(Value::Null).await.assert_invalid(&["fee_target"]);
    post(json!("mes:2027-03")).await.assert_redirect();
    assert_eq!(f.s.due().await?.len(), 2);
    Ok(())
}

#[laravel::test]
async fn only_who_sees_the_case_and_manages_the_finances_answers(app: Application) -> laravel::Result<()> {
    let f = funds(&app).await?;
    let s = &f.s;
    let statement = f.keep(Some(s.case.id), 200_000, is("nenhum")).await?;
    let url = format!("{PATH}/prestacoes/{statement}/honorario");
    let put = async |user: &User, case: i64| {
        app.put(&url)
            .acting_as(user)
            .json(json!({"fee_case_id":case,"fee_target":"mes:2027-01"}))
            .await
    };
    let reader = member_with_permissions(&s.firm, &["finance.view"]).await?;
    assert!([403, 404].contains(&put(&reader, s.case.id).await.status().as_u16()));
    let elsewhere = create!(Firm::factory() {}).await?;
    let foreign = create!(LegalCase::factory() { firm_id: elsewhere.id }).await?;
    put(&s.admin, foreign.id).await.assert_status(404);

    let mut case = LegalCase::find_or_fail(s.case.id).await?;
    case.seal(s.admin.id).await?;
    let clerk = member_with_permissions(&s.firm, &["finance.view", "finance.manage"]).await?;
    put(&clerk, s.case.id).await.assert_status(404);
    let page = app.get(PATH).acting_as(&clerk).await.assert_ok().assert_inertia();
    let choices = page.prop("fee_choices").unwrap().as_array().unwrap().clone();
    assert!(
        choices.iter().all(|choice| choice["case_id"] != s.case.id),
        "{choices:?}"
    );
    Ok(())
}
