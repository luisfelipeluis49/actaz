//! Whose note the city returned: ours, another one, or one that cannot be compared (#459, ADR 0086).

use laravel::testing::prelude::*;

use super::sao_paulo_city::{LOOKUP, Note, found};
use super::sao_paulo_flow::{city, city_firm, invoice_mirror, issue};

const ANOTHER_CNPJ: &str = "88888888000191";

/// Our own note with something changed.
fn note(change: fn(&mut Note)) -> Note {
    let mut note = Note::default();
    change(&mut note);
    note
}

/// Another system may have used the same series: its note is never taken for ours.
#[laravel::test]
async fn a_note_that_is_not_ours_becomes_a_conflict_and_nothing_is_sent(app: Application) -> laravel::Result<()> {
    let foreign = [
        note(|n| n.taker = ANOTHER_CNPJ),
        note(|n| n.final_amount = "999.99"),
        note(|n| n.issuer = ANOTHER_CNPJ),
        note(|n| n.rps_date = "2027-03-01"),
        note(|n| n.status = "C"),
        // What differs counts, also beside values that are missing.
        note(|n| (n.taker, n.rps_date, n.issued_at) = (ANOTHER_CNPJ, "", "")),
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

/// A value that the city leaves out, or writes in a way ActaZ cannot read, says nothing about whose note it is. Nobody is
/// asked to confirm "not ours", and no second note can follow.
#[laravel::test]
async fn a_note_that_cannot_be_compared_is_never_called_another_one(app: Application) -> laravel::Result<()> {
    let incomplete = [
        ("o CPF ou CNPJ do cliente", note(|n| n.taker = "")),
        // The service value without CBS and IBS, and no final amount.
        ("o valor cobrado", note(|n| n.amount = "934.73")),
        ("o valor cobrado", note(|n| n.final_amount = "1.000,00")),
        ("a data do RPS", note(|n| n.rps_date = "")),
        ("a data do RPS", note(|n| n.rps_date = "05/03/2027")),
        ("a data de emissão", note(|n| n.issued_at = "")),
    ];
    for (what, note) in incomplete {
        let fx = city_firm(&app, "producao").await?;
        let (_pfx, city) = city(vec![found(&[note])]).await;
        let doc = issue(&fx, &city.released()).await?;
        assert_eq!(doc.status, "incerta", "{what}");
        assert_eq!(doc.rejection_code.as_deref(), Some("NOTA_LOCALIZADA"), "{what}");
        assert_eq!(doc.nfse_number.as_deref(), Some("321"), "{what}");
        let message = doc.rejection_message.unwrap_or_default();
        assert!(message.contains(what), "{message}");
        assert_eq!(city.actions(), [LOOKUP], "nothing is sent");
        assert_eq!(invoice_mirror(&fx).await?, (None, None));
    }
    Ok(())
}

/// The same day and the same amount in another notation are not another note. As a conflict, an administrator could
/// answer "not ours", and a second note would follow.
#[laravel::test]
async fn our_note_in_another_notation_is_still_ours(app: Application) -> laravel::Result<()> {
    for note in [
        note(|n| (n.rps_date, n.amount) = ("2027-03-05T00:00:00", "1000.0")),
        note(|n| (n.rps_date, n.amount, n.final_amount) = ("2027-03-05-03:00", "934.73", "1000.00")),
        note(|n| (n.rps_date, n.amount) = ("2027-03-05Z", "01000")),
    ] {
        let fx = city_firm(&app, "producao").await?;
        let sent = format!("{} {} {}", note.rps_date, note.amount, note.final_amount);
        let (_pfx, city) = city(vec![found(&[note])]).await;
        let doc = issue(&fx, &city.released()).await?;
        assert_eq!(doc.status, "autorizada", "{sent}: {:?}", doc.rejection_message);
    }
    Ok(())
}
