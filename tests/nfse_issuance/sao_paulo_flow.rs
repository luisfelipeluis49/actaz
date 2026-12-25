//! São Paulo notes through the same shared states as the national provider: the city is played on this
//! machine, everything else is the product's own code (#439).

use std::sync::Arc;
use std::time::Duration;

use app::services::nfse::routing::IBGE_SAO_PAULO;
use app::services::nfse::{
    self, AttemptRef, FakeNfseProvider, NfseDocumentSummary, NfseProvider, NfseTransportError, UpdateNfseSettingsInput,
    install_test_provider_for_firm,
};
use laravel::db;
use laravel::testing::prelude::*;

use crate::common::certs::GeneratedPfx;

use super::fixtures::{COMPETENCE, TODAY, national_fixture, national_settings, set_iss, start_rules_on, travel};
use super::hardening::insert_stale_doc;
use super::lifecycle_and_http::{NfseFixture, current_confirmation, enroll_test_certificate, seeded_firm_and_admin};
use super::recheck_high::emit_company_invoice_for_iss_test;
use super::sao_paulo_city::{
    CANCEL, LOOKUP, MockCity, Note, Reply, SEND, TEST_SEND, cancel_accepted, city_client, found, lookup_refused,
    lot_accepted, lot_refused, lot_reply, not_found, test_certificate,
};

/// Complete settings of a firm outside Simples in São Paulo.
pub(super) fn sao_paulo_city_settings(environment: &str) -> UpdateNfseSettingsInput {
    let mut settings = national_settings();
    settings.environment = environment.to_owned();
    settings.confirm_production = environment == "producao";
    settings.municipality_ibge = Some(IBGE_SAO_PAULO.to_owned());
    settings.municipality_convenio = "emissor_proprio".to_owned();
    settings.national_service_code = None;
    settings.municipal_service_code = Some("03220".to_owned());
    settings.nbs_code = Some("113011000".to_owned());
    settings.ibscbs_cst = Some("200".to_owned());
    settings.ibscbs_c_class_trib = Some("200052".to_owned());
    settings.tax_rules.confirm_ibscbs_reduction = true;
    settings.rps_taxation = Some("T".to_owned());
    settings
}

pub(super) async fn client_of(fx: &NfseFixture) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT client_contact_id FROM invoices WHERE id = {fx.invoice_id}")
            .scalar::<i64>()
            .await?
            .expect("client"),
    )
}

/// A firm outside Simples in the first month of the rules, with an invoice of R$ 1.000,00 to a company, which withholds
/// ISS and IRRF.
pub(super) async fn city_firm(app: &Application, environment: &str) -> laravel::Result<NfseFixture> {
    travel(app, TODAY)?;
    start_rules_on(app, COMPETENCE).await;
    let (firm, admin) = seeded_firm_and_admin().await?;
    db::query!("UPDATE firms SET tax_regime = 'lucro_presumido', iss_fixo = FALSE WHERE id = {firm.id}")
        .update()
        .await?;
    set_iss(firm.id, Some(500), true).await?;
    // The reduction decides the ISS that the invoice withholds.
    nfse::save_settings(&firm, &admin, sao_paulo_city_settings(environment)).await?;
    let invoice_id = emit_company_invoice_for_iss_test(firm.id, admin.id, COMPETENCE).await?;
    let cert_id = enroll_test_certificate(&firm, &admin).await?;
    let fx = NfseFixture {
        firm,
        admin,
        invoice_id,
        cert_id,
    };
    let contact_id = client_of(&fx).await?;
    nfse::save_client_details(fx.firm.id, contact_id, fx.admin.id, city_client()).await?;
    Ok(fx)
}

async fn issue(fx: &NfseFixture, provider: &dyn NfseProvider) -> laravel::Result<NfseDocumentSummary> {
    let preview = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert_eq!(preview.blocking_issues, Vec::<String>::new());
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, provider).await
}

async fn city(replies: Vec<Reply>) -> (GeneratedPfx, MockCity) {
    let (pfx, _) = test_certificate().await;
    let city = MockCity::start(&pfx, replies).await;
    (pfx, city)
}

type InvoiceMirror = (Option<String>, Option<String>);

async fn invoice_mirror(fx: &NfseFixture) -> laravel::Result<InvoiceMirror> {
    Ok(
        db::query!("SELECT nsfe_number, nsfe_issued_on::text FROM invoices WHERE id = {fx.invoice_id}")
            .select_one_as::<InvoiceMirror>()
            .await?
            .expect("invoice"),
    )
}

fn sent_lots(city: &MockCity) -> Vec<String> {
    let calls = city.calls().into_iter().filter(|call| call.action == SEND);
    calls.map(|call| call.message).collect()
}

#[laravel::test]
async fn a_note_is_issued_and_cancelled_through_the_shared_states(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "producao").await?;
    let cancelled = Note {
        status: "C",
        ..Note::default()
    };
    let (_pfx, city) = city(vec![
        not_found(),
        lot_accepted(1, 321),
        found(&[Note::default()]),
        cancel_accepted(),
        found(&[cancelled]),
    ])
    .await;
    let provider = city.released();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(provider.clone()));

    let doc = issue(&fx, &provider).await?;
    assert_eq!(
        (doc.status.as_str(), doc.nfse_number.as_deref()),
        ("autorizada", Some("321"))
    );
    let mirror = (Some("321".to_owned()), Some("2027-03-05".to_owned()));
    assert_eq!(invoice_mirror(&fx).await?, mirror);
    assert_printable(&app, &fx).await;

    let reason = "Erro de preenchimento identificado na conferencia";
    let doc = nfse::cancel_authorized(fx.firm.id, fx.invoice_id, "1", reason, &fx.admin).await?;
    assert_eq!(doc.status, "cancelada");
    assert_eq!(city.actions(), [LOOKUP, SEND, LOOKUP, CANCEL, LOOKUP]);
    Ok(())
}

/// The client's document comes from the city's own XML, without the national system's name or QR code.
async fn assert_printable(app: &Application, fx: &NfseFixture) {
    let renderer = crate::common::pdf::fake_renderer(app);
    app.get(format!("/erp/financeiro/faturamento/{}/nfse/danfse", fx.invoice_id))
        .acting_as(&fx.admin)
        .await
        .assert_ok();
    let html = renderer.pages().remove(0).html;
    for text in [
        "NFS-e da Prefeitura de São Paulo nº 321",
        "ABCD1234",
        "05/03/2027",
        "Empresa Tomadora Ltda",
        // The taxes of the city's own note, not the ones of the preview.
        "<th>ISS</th><td>R$ 50,00</td>",
        "<th>CBS</th><td>R$ 64,42</td>",
        "<th>IBS</th><td>R$ 0,62</td>",
        "<th>CSLL retida</th><td>R$ 10,00</td>",
    ] {
        assert!(html.contains(text), "{text}");
    }
    assert!(!html.contains("DANFSe"));
}

/// Another system may have used the same series: its note is never taken for ours.
#[laravel::test]
async fn a_note_that_is_not_ours_becomes_a_conflict_and_nothing_is_sent(app: Application) -> laravel::Result<()> {
    let foreign = [
        Note {
            taker: "88888888000191",
            ..Note::default()
        },
        Note {
            amount: "999.99",
            ..Note::default()
        },
        Note {
            issuer: "88888888000191",
            ..Note::default()
        },
        Note {
            rps_date: "2027-03-01",
            ..Note::default()
        },
        Note {
            status: "C",
            ..Note::default()
        },
    ];
    for note in foreign {
        let fx = city_firm(&app, "producao").await?;
        let (_pfx, city) = city(vec![found(&[note])]).await;
        let doc = issue(&fx, &city.released()).await?;
        assert_eq!(doc.status, "incerta");
        assert_eq!(doc.rejection_code.as_deref(), Some("CONFLITO_NOTA"));
        assert_eq!(city.actions(), [LOOKUP]);
        assert_eq!(invoice_mirror(&fx).await?, (None, None));
    }
    Ok(())
}

/// The same day and the same amount in another notation are not another note. As a conflict, an administrator could
/// answer "not ours", and a second note would follow.
#[laravel::test]
async fn our_note_in_another_notation_is_still_ours(app: Application) -> laravel::Result<()> {
    for (rps_date, amount) in [
        ("2027-03-05T00:00:00", "1000.0"),
        ("2027-03-05-03:00", "1000.00"),
        ("2027-03-05Z", "01000"),
    ] {
        let fx = city_firm(&app, "producao").await?;
        let note = Note {
            rps_date,
            amount,
            ..Note::default()
        };
        let (_pfx, city) = city(vec![found(&[note])]).await;
        let doc = issue(&fx, &city.released()).await?;
        assert_eq!(
            doc.status, "autorizada",
            "{rps_date} {amount}: {:?}",
            doc.rejection_message
        );
    }
    Ok(())
}

#[laravel::test]
async fn a_test_reply_with_a_note_number_asks_for_a_check(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "homologacao").await?;
    let (_pfx, city) = city(vec![lot_accepted(1, 321)]).await;
    let doc = issue(&fx, &city.unreleased()).await?;
    assert_eq!(doc.status, "validada_teste");
    assert_eq!(doc.rejection_code.as_deref(), Some("TESTE_COM_NOTA"));
    assert!(
        doc.rejection_message
            .as_deref()
            .is_some_and(|text| text.contains("nº 321"))
    );
    assert!(
        doc.rejection_guidance
            .as_deref()
            .is_some_and(|text| text.contains("Confira o número no portal"))
    );
    assert_eq!(invoice_mirror(&fx).await?, (None, None));
    Ok(())
}

#[laravel::test]
async fn an_accepted_lot_without_confirmation_is_recovered_by_a_lookup(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "producao").await?;
    let undated = Note {
        issued_at: "",
        ..Note::default()
    };
    let (_pfx, city) = city(vec![
        not_found(),
        lot_accepted(1, 321),
        Reply::Http(503),
        found(&[undated]),
        found(&[Note::default()]),
    ])
    .await;
    let provider = city.released();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(provider.clone()));
    assert_eq!(issue(&fx, &provider).await?.status, "incerta");
    // The number stays while nothing confirms the note. Without a readable date it stays open, so the next lookup can still settle it.
    assert_eq!(
        nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin)
            .await?
            .status,
        "incerta"
    );
    let doc = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!(
        (doc.status.as_str(), doc.nfse_number.as_deref()),
        ("autorizada", Some("321"))
    );
    assert_eq!(sent_lots(&city).len(), 1);
    Ok(())
}

/// The lookup before the first sending got no clear answer: nothing left, and the page can say so. That ends
/// as soon as the city shows a note for this RPS, because closing the attempt could lead to a second one.
#[laravel::test]
async fn a_first_send_stopped_by_an_unclear_lookup_records_that_nothing_left(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "producao").await?;
    let undated = Note {
        issued_at: "",
        ..Note::default()
    };
    let (_pfx, city) = city(vec![lookup_refused(&["9999"]), Reply::Http(503), found(&[undated])]).await;
    let provider = city.released();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(provider.clone()));
    let doc = issue(&fx, &provider).await?;
    assert_eq!((doc.status.as_str(), doc.nothing_sent), ("incerta", true));
    assert_eq!(doc.rejection_code.as_deref(), Some("9999"));
    let doc = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!((doc.status.as_str(), doc.nothing_sent), ("incerta", true));

    let doc = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!((doc.status.as_str(), doc.nothing_sent), ("incerta", false));
    assert_eq!(doc.rejection_code.as_deref(), Some("NOTA_LOCALIZADA"));
    assert_eq!(doc.nfse_number.as_deref(), Some("321"));
    let attempt = AttemptRef {
        firm_id: fx.firm.id,
        invoice_id: fx.invoice_id,
        document_id: doc.id,
    };
    let reason = "A consulta nao respondeu e nada foi enviado";
    assert!(
        nfse::close_attempt(&fx.firm, attempt, reason, true, &fx.admin)
            .await
            .is_err()
    );
    assert_eq!(city.actions(), [LOOKUP; 3]);
    Ok(())
}

/// Sends the first RPS to a city that never answers, and returns the lot it received.
async fn send_into_silence(fx: &NfseFixture) -> laravel::Result<String> {
    let (_pfx, city) = city(vec![not_found(), Reply::Silence]).await;
    let provider = city.released_with_timeout(Duration::from_secs(2));
    assert_eq!(issue(fx, &provider).await?.status, "incerta");
    Ok(sent_lots(&city).remove(0))
}

/// After "not found" the same signed RPS is sent again. The city refuses it, which says nothing about the
/// first sending, so no new number is used.
#[laravel::test]
async fn a_refused_resend_never_gets_a_new_number(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "producao").await?;
    let first_lot = send_into_silence(&fx).await?;
    let (_pfx, city) = city(vec![not_found(), not_found(), lot_refused(&["1206"])]).await;
    let provider = city.released();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(provider.clone()));
    let doc = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!(doc.status, "nao_localizada");
    let doc = issue(&fx, &provider).await?;
    assert_eq!(doc.status, "incerta");
    assert_eq!(doc.rejection_code.as_deref(), Some("REENVIO_RECUSADO"));
    let reason = doc.rejection_message.as_deref().unwrap_or_default();
    assert!(reason.contains("(1206)"), "{reason}");
    assert_eq!(
        sent_lots(&city),
        [first_lot],
        "a resend repeats the stored request unchanged"
    );
    let preview = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert!(!preview.can_issue);
    Ok(())
}

/// The refusal of a first sending settles it, and the next attempt gets a new number.
#[laravel::test]
async fn a_number_belongs_to_one_request_forever(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "producao").await?;
    let second = Note {
        number: 322,
        rps_number: 2,
        ..Note::default()
    };
    let refused = vec![not_found(), lot_refused(&["1206"])];
    let renumbered = vec![not_found(), lot_accepted(2, 322), found(&[second])];
    let (_pfx, city) = city([refused, renumbered].concat()).await;
    let provider = city.released();
    let doc = issue(&fx, &provider).await?;
    assert_eq!(doc.status, "rejeitada");
    assert_eq!(doc.rejection_code.as_deref(), Some("1206"));
    let doc = issue(&fx, &provider).await?;
    assert_eq!(doc.status, "autorizada");
    assert_eq!(doc.nfse_number.as_deref(), Some("322"));

    let lots = sent_lots(&city);
    assert!(lots[0].contains("<NumeroRPS>1</NumeroRPS>"));
    assert!(lots[1].contains("<NumeroRPS>2</NumeroRPS>"));
    Ok(())
}

#[laravel::test]
async fn the_test_mode_ends_as_a_validation_without_a_note(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "homologacao").await?;
    let (_pfx, city) = city(vec![lot_reply(true, "")]).await;
    let doc = issue(&fx, &city.unreleased()).await?;
    assert_eq!((doc.status.as_str(), doc.nfse_number), ("validada_teste", None));
    assert_eq!(city.actions(), [TEST_SEND]);
    assert_eq!(invoice_mirror(&fx).await?, (None, None));
    Ok(())
}

/// A lookup asks about the note that was sent. With today's settings it would ask for another registration,
/// or in test mode for nothing at all, and "not found" would open the way to a second note.
#[laravel::test]
async fn changed_settings_never_redirect_the_lookup_of_a_sent_note(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "producao").await?;
    send_into_silence(&fx).await?;
    let mut changed = sao_paulo_city_settings("homologacao");
    changed.municipal_registration = Some("87654321".to_owned());
    changed.dps_series = Some("00002".to_owned());
    nfse::save_settings(&fx.firm, &fx.admin, changed).await?;

    let (_pfx, city) = city(vec![found(&[Note::default()])]).await;
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(city.released()));
    let doc = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!(
        (doc.environment.as_str(), doc.status.as_str()),
        ("producao", "autorizada")
    );
    assert_eq!(city.actions(), [LOOKUP]);
    let asked = &city.calls()[0].message;
    for part in [
        "<InscricaoPrestador>12345678</InscricaoPrestador>",
        "<SerieRPS>00001</SerieRPS>",
    ] {
        assert!(asked.contains(part), "{part}");
    }
    Ok(())
}

/// A firm that moves to São Paulo starts to issue at the city, and its earlier notes stay with the national system.
#[laravel::test]
async fn an_older_note_stays_with_the_provider_that_received_it(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    let national = FakeNfseProvider::new();
    national.push_emit(Err(NfseTransportError::Timeout));
    let doc = issue(&fx, &national).await?;
    assert_eq!(
        (doc.provider.as_str(), doc.status.as_str()),
        ("sefin_nacional", "incerta")
    );

    nfse::save_settings(&fx.firm, &fx.admin, sao_paulo_city_settings("homologacao")).await?;
    let preview = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert_eq!(preview.provider_code.as_deref(), Some("sao_paulo"));

    let own = nfse::resolve_provider_by_code(fx.firm.id, &doc.provider).expect("provider of the older note");
    assert_eq!(own.code(), "sefin_nacional");
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(national.clone()));
    nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!(national.recorded_queries(), [doc.dps_id]);
    Ok(())
}

/// Nothing was sent for a draft left behind, so it follows today's settings: later lookups must ask the
/// authority that receives it now, not the one of the first attempt.
#[laravel::test]
async fn a_resumed_draft_belongs_to_the_provider_that_sends_it(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "producao").await?;
    let draft_id = "DPS355030821122233300018100001000000000000001";
    insert_stale_doc(fx.firm.id, fx.invoice_id, "producao", "preparada", 1, draft_id).await?;
    let (_pfx, city) = city(vec![not_found(), lot_accepted(1, 321), found(&[Note::default()])]).await;
    let doc = issue(&fx, &city.released()).await?;
    assert_eq!(
        (doc.provider.as_str(), doc.status.as_str()),
        ("sao_paulo", "autorizada")
    );
    assert_ne!(doc.dps_id, draft_id);
    assert_eq!(city.actions(), [LOOKUP, SEND, LOOKUP]);
    Ok(())
}
