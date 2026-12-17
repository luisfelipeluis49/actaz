use super::candidates::candidate_page;
use super::disclose::disclose_hits;
use super::*;
use crate::models::legal_case::CaseText;
use crate::models::{Contact, Firm, LegalCase};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test(app = crate::testing::create)]
async fn sealing_after_candidate_load_redacts_before_disclosure(app: Application) -> laravel::Result<()> {
    app.seed(crate::seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let actor = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let contact = create!(Contact::factory() { firm_id: firm.id }).await?;
    db::transaction(async |tx| {
        super::super::crm_funnel::lock_funnel(tx, firm.id).await?;
        let firm_id = firm.id;
        let contact_id = contact.id;
        query!("SELECT id FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id} FOR UPDATE")
            .scalar::<i64>()
            .await?;
        super::super::crm_funnel::create_initial_opportunity(
            tx,
            firm_id,
            contact_id,
            laravel::time::civil::date(2026, 12, 4),
            None,
            "outro",
        )
        .await
    })
    .await?;
    let opportunity = Opportunity::query()
        .filter(Opportunity::firm_id.eq(firm.id) & Opportunity::contact_id.eq(contact.id))
        .first_or_fail()
        .await?;
    let name = "Companhia Acácia";
    let mut legal_case = create!(LegalCase::factory() { firm_id: firm.id, opposing_party: name }).await?;
    let candidate = candidate_page(Source::CaseOpponent, firm.id, contact.id, legal_case.id - 1, 1)
        .await?
        .pop()
        .unwrap();
    assert!(!candidate.sealed);
    let initially_visible = HashSet::from([legal_case.id]);

    legal_case
        .write_text(
            CaseText {
                title: "Título protegido".into(),
                opposing_party: Some(name.into()),
                ..Default::default()
            },
            true,
        )
        .await?;

    for redact_sealed in [false, true] {
        let (screening, metadata) = disclose_hits(
            &opportunity,
            &actor,
            vec![MatchedCandidate {
                id: candidate.id,
                source: Source::CaseOpponent,
                label: "case_opponent",
                was_sealed: candidate.sealed,
                name: candidate.name.clone().unwrap(),
                hits: vec![Hit {
                    fingerprints: vec!["fixture".into()],
                    kind: MatchKind::ExactName,
                    cleared: false,
                }],
            }],
            &initially_visible,
            redact_sealed,
        )
        .await?;
        assert!(screening.report.unresolved);
        assert!(screening.fingerprints.is_empty());
        assert!(screening.report.sealed_disclosures.is_empty());
        assert_eq!(metadata, json!({"hits":1,"unresolved":1}));
        let report = json!(screening.report);
        assert_eq!(report["hits"][0]["source"], "sealed_case");
        assert_eq!(report["hits"][0]["case_id"], serde_json::Value::Null);
        assert!(!report.to_string().contains(name));
    }
    Ok(())
}
