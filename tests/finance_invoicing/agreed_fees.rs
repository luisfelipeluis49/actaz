//! Agreed fees on invoices (#519, ADR 0099): what the calendar makes due is billed once, by a person.
use super::*;
use crate::common::finance::category;
use app::services::case_fees;
use app::services::fee_billing::{self, Pause, PlanInput, PlannedInstalment};
use app::services::invoicing::{FeeKey, NewDraft};

pub(super) const LIST: &str = "/erp/financeiro/faturamento";

pub(super) struct Scene {
    pub(super) firm: Firm,
    pub(super) admin: User,
    pub(super) client: Contact,
    pub(super) case: LegalCase,
    pub(super) member: i64,
}

/// A case on 2027-03-10.
pub(super) async fn scene(app: &Application) -> laravel::Result<Scene> {
    let (firm, admin, client, case) = setup().await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    let member = crate::common::members::member(firm.id, admin.id).await?;
    Ok(Scene {
        firm,
        admin,
        client,
        case,
        member,
    })
}

impl Scene {
    /// A new version, in the place of the one before it.
    pub(super) async fn agree(&self, kind: &str, amount_cents: i64, from: &str) -> laravel::Result<i64> {
        self.agree_as(kind, amount_cents, from, Some(false)).await
    }

    pub(super) async fn agree_as(
        &self,
        kind: &str,
        amount_cents: i64,
        from: &str,
        adds_to_previous: Option<bool>,
    ) -> laravel::Result<i64> {
        self.agree_in_place_of(kind, amount_cents, from, (adds_to_previous, &[]))
            .await
    }

    /// `replaced`: the newest version of each fee that it takes the place of.
    pub(super) async fn agree_in_place_of(
        &self,
        kind: &str,
        amount_cents: i64,
        from: &str,
        (adds_to_previous, replaced): (Option<bool>, &[i32]),
    ) -> laravel::Result<i64> {
        let hourly_config_id = match kind {
            "hora" => Some(self.hourly_config().await?),
            _ => None,
        };
        let agreement = case_fees::NewAgreement {
            case_id: self.case.id,
            client_contact_id: Some(self.client.id),
            fee_kind: kind,
            amount_cents: Some(amount_cents).filter(|cents| *cents > 0),
            success_bps: (kind == "exito").then_some(2_000),
            minimum_cents: None,
            hourly_config_id,
            contract_reference: Some("Contrato 1"),
            contract_reference_date: Some(from),
            contract_filed_on: None,
            retention_clause: None,
            effective_on: from,
            previous_fee: case_fees::PreviousFee {
                adds: adds_to_previous,
                replaced,
            },
            membership_id: self.member,
            actor_id: self.admin.id,
        };
        case_fees::create_agreement(self.firm.id, agreement).await
    }

    async fn hourly_config(&self) -> laravel::Result<i64> {
        let (firm, case) = (self.firm.id, self.case.id);
        let config =
            query!("INSERT INTO case_billing_configs(firm_id,legal_case_id) VALUES({firm},{case}) RETURNING id");
        Ok(config.scalar::<i64>().await?.expect("config"))
    }

    pub(super) fn plan(&self, revision: i32) -> PlanInput<'static> {
        PlanInput {
            case_id: self.case.id,
            revision,
            first_month: None,
            last_month: None,
            pauses: Vec::new(),
            open_instalments: &[],
            instalments: Vec::new(),
            given_up: &[],
            given_up_rests: &[],
            charged_before_cents: 0,
            membership_id: self.member,
            actor_id: self.admin.id,
        }
    }

    pub(super) async fn save(&self, plan: PlanInput<'_>) -> laravel::Result<()> {
        fee_billing::save_plan(self.firm.id, plan).await
    }

    /// The instalments that the form of the plan can change, by due date.
    pub(super) async fn open(&self) -> laravel::Result<Vec<i64>> {
        let book = fee_billing::book(self.firm.id, self.case.id).await?;
        let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
        Ok(book.editable_instalments(today).map(|part| part.id).collect())
    }

    /// A fixed fee in instalments of (due date, cents).
    pub(super) async fn fixed(&self, parts: &[(&str, i64)]) -> laravel::Result<()> {
        let total = parts.iter().map(|part| part.1).sum();
        self.agree("contratual_fixo", total, "2027-01-01").await?;
        self.save(PlanInput {
            instalments: planned(parts),
            ..self.plan(0)
        })
        .await
    }

    /// (code, cents) of what is listed in "Falta algo para faturar".
    pub(super) async fn missing(&self) -> laravel::Result<Vec<(String, String)>> {
        let fees = invoicing::agreed_fees(self.firm.id).await?;
        let own = fees.blocked.into_iter().filter(|row| row.legal_case_id == self.case.id);
        Ok(own.map(|row| (row.missing, row.amount_cents)).collect())
    }

    /// A monthly fee of R$ 1.500,00, billed since January.
    pub(super) async fn retainer(&self) -> laravel::Result<()> {
        self.agree("contratual_mensal", 150_000, "2027-01-01").await?;
        self.save(PlanInput {
            first_month: Some("2027-01"),
            ..self.plan(0)
        })
        .await
    }

    /// (code, cents) of what the queue offers.
    pub(super) async fn due(&self) -> laravel::Result<Vec<(String, String)>> {
        let fees = invoicing::agreed_fees(self.firm.id).await?;
        let own = fees.due.into_iter().filter(|row| row.legal_case_id == self.case.id);
        Ok(own.map(|row| (row.fee, row.amount_cents)).collect())
    }

    pub(super) fn month(&self, month: &str) -> String {
        format!("mensal:{}:{month}", self.case.id)
    }

    pub(super) async fn draft(&self, fees: &[&str]) -> laravel::Result<i64> {
        let fees: Vec<FeeKey> = fees.iter().map(|code| FeeKey::parse(code).expect("code")).collect();
        let draft = NewDraft {
            client_id: self.client.id,
            time_entry_ids: &[],
            case_expense_ids: &[],
            fees: &fees,
            competence_month: "2027-03-01",
            public_body_payer: false,
            client_is_company: None,
            client_is_simples_nacional: None,
            free_text: None,
            created_by: self.admin.id,
        };
        invoicing::create_draft_from(self.firm.id, draft).await
    }

    pub(super) async fn emit(&self, draft: i64) -> laravel::Result<String> {
        let category = category(self.firm.id, "honorarios_contratuais").await?;
        invoicing::emit(self.firm.id, draft, category, "2027-03-31", "2027-03-10", self.admin.id).await
    }
}

pub(super) fn planned<'a>(parts: &[(&'a str, i64)]) -> Vec<PlannedInstalment<'a>> {
    let part = |&(due_on, amount_cents): &(&'a str, i64)| PlannedInstalment { due_on, amount_cents };
    parts.iter().map(part).collect()
}

pub(super) fn codes(due: &[(String, String)]) -> Vec<&str> {
    due.iter().map(|(code, _)| code.as_str()).collect()
}

#[laravel::test]
async fn a_retainer_without_hours_is_billed_once_for_each_month(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let [january, february, march] = ["2027-01", "2027-02", "2027-03"].map(|month| s.month(month));
    assert_eq!(codes(&s.due().await?), [&january, &february, &march]);

    app.post(LIST)
        .acting_as(&s.admin)
        .json(json!({"client_id":s.client.id,"fees":[january,february],"competence_month":"2027-03-01"}))
        .await
        .assert_redirect();
    let draft = query!("SELECT id FROM invoices WHERE firm_id={s.firm.id} AND client_contact_id={s.client.id}")
        .scalar::<i64>()
        .await?
        .expect("draft");
    assert_eq!(codes(&s.due().await?), [&march], "a draft holds its months");
    s.emit(draft).await?;
    let (status, gross): (String, i64) = query!("SELECT status,gross_cents FROM invoices WHERE id={draft}")
        .select_one_as()
        .await?
        .expect("invoice");
    assert_eq!((status.as_str(), gross), ("emitida", 300_000));

    let again = app
        .post(LIST)
        .acting_as(&s.admin)
        .json(json!({"client_id":s.client.id,"fees":[january],"competence_month":"2027-03-01"}))
        .await;
    again.assert_invalid(&["fees"]);

    // The next month becomes due by itself; its invoice does not.
    app.travel_to("2027-04-01T15:00:00Z".parse::<Timestamp>()?);
    assert_eq!(codes(&s.due().await?), [march, s.month("2027-04")]);
    let invoices =
        query!("SELECT count(*) FROM invoices WHERE firm_id={s.firm.id} AND client_contact_id={s.client.id}")
            .scalar::<i64>()
            .await?;
    assert_eq!(invoices, Some(1));
    Ok(())
}

#[laravel::test]
async fn two_people_who_bill_the_same_month_at_once_make_one_invoice(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let march = s.month("2027-03");
    let fees = [march.as_str()];
    let (first, second) = tokio::join!(s.draft(&fees), s.draft(&fees));
    assert_eq!([first.is_ok(), second.is_ok()].iter().filter(|done| **done).count(), 1);
    let error = first.and(second).expect_err("one of them is refused").to_string();
    assert!(!error.contains("invoice_items"), "a person can read it: {error}");
    let held = query!(
        "SELECT count(*) FROM invoice_items WHERE firm_id={s.firm.id} AND fee_case_id={s.case.id} AND reservation_active"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(held, Some(1));
    Ok(())
}

/// The unique index holds when a writer forgets the lock.
#[laravel::test]
async fn the_database_refuses_the_same_month_twice(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let first = s.draft(&[&s.month("2027-02")]).await?;
    let second = s.draft(&[&s.month("2027-03")]).await?;
    let copied = query!(
        "INSERT INTO invoice_items(firm_id,invoice_id,kind,description,amount_cents,reservation_active,fee_case_id,fee_month)
         SELECT firm_id,{second},kind,description,amount_cents,true,fee_case_id,fee_month FROM invoice_items WHERE invoice_id={first}"
    )
    .insert()
    .await;
    assert!(copied.is_err());
    Ok(())
}

#[laravel::test]
async fn an_end_and_a_pause_leave_their_months_out(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let pause = |from_month, to_month| PlanInput {
        first_month: Some("2027-01"),
        pauses: vec![Pause { from_month, to_month }],
        ..s.plan(1)
    };
    s.save(pause("2027-02", Some("2027-02"))).await?;
    assert_eq!(codes(&s.due().await?), [s.month("2027-01"), s.month("2027-03")]);

    let ended = PlanInput {
        first_month: Some("2027-01"),
        last_month: Some("2027-02"),
        ..s.plan(2)
    };
    s.save(ended).await?;
    assert_eq!(codes(&s.due().await?), [s.month("2027-01"), s.month("2027-02")]);

    // An open pause lasts until somebody ends it.
    let open = PlanInput {
        revision: 3,
        ..pause("2027-02", None)
    };
    s.save(open).await?;
    app.travel_to("2027-09-10T15:00:00Z".parse::<Timestamp>()?);
    assert_eq!(codes(&s.due().await?), [s.month("2027-01")]);
    Ok(())
}

#[laravel::test]
async fn a_month_is_free_again_when_its_draft_or_invoice_goes_away(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let march = s.month("2027-03");
    let before = s.due().await?;
    let draft = s.draft(&[&march]).await?;
    app.delete(format!("{LIST}/{draft}"))
        .acting_as(&s.admin)
        .await
        .assert_redirect();
    assert_eq!(s.due().await?, before);

    let draft = s.draft(&[&march]).await?;
    let item = invoicing::draft_items(s.firm.id, draft, (0, false)).await?.remove(0).id;
    app.delete(format!("{LIST}/{draft}/itens/{item}"))
        .acting_as(&s.admin)
        .await
        .assert_redirect();
    assert_eq!(s.due().await?, before);

    let draft = s.draft(&[&march]).await?;
    s.emit(draft).await?;
    invoicing::cancel(s.firm.id, draft, "Emitida por engano", s.admin.id).await?;
    assert_eq!(s.due().await?, before);
    Ok(())
}

#[laravel::test]
async fn a_fixed_fee_is_billed_by_its_instalments(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.agree("contratual_fixo", 1_000_000, "2027-01-01").await?;
    assert!(s.due().await?.is_empty(), "nobody said how to bill it");
    let short = PlanInput {
        instalments: planned(&[("2027-03-20", 600_000)]),
        ..s.plan(0)
    };
    assert!(s.save(short).await.is_err(), "R$ 4.000,00 would be forgotten");
    let whole = PlanInput {
        instalments: planned(&[("2027-03-20", 600_000), ("2027-08-20", 400_000)]),
        ..s.plan(0)
    };
    s.save(whole).await?;

    let due = s.due().await?;
    assert_eq!(due.len(), 1, "the second one is due in August");
    assert_eq!(due[0].1, "600000");
    let draft = s.draft(&[&due[0].0]).await?;
    s.emit(draft).await?;
    assert!(s.due().await?.is_empty());
    assert!(s.draft(&[&due[0].0]).await.is_err());

    // What an invoice charged stays; only the rest can be planned again.
    let open = s.open().await?;
    let rest = PlanInput {
        open_instalments: &open,
        instalments: planned(&[("2027-03-25", 400_000)]),
        ..s.plan(1)
    };
    s.save(rest).await?;
    let due = s.due().await?;
    assert_eq!(
        due.iter().map(|(_, cents)| cents.as_str()).collect::<Vec<_>>(),
        ["400000"]
    );
    Ok(())
}
