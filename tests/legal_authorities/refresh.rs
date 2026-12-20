use app::jobs::RefreshLegalAuthorities;
use app::models::{LegalAuthority, LegalAuthorityRevision};
use app::services::legal_authorities::{FixtureAuthoritySource, compute_text_sha256};
use laravel::db;
use laravel::testing::prelude::*;

use super::{sample_record, ts};

fn initial_refresh_fixtures() -> (
    app::services::legal_authorities::AuthorityImportRecord,
    app::services::legal_authorities::AuthorityImportRecord,
    app::services::legal_authorities::AuthorityImportRecord,
) {
    let mut rec_text = sample_record(
        "STJ",
        "sumula",
        "Súmula 382",
        "Juros remuneratórios",
        "Texto original da Súmula 382.",
        "https://scon.stj.jus.br/SCON/sumstj/toc.jsp?livre=%27382%27.num.",
    );
    rec_text.validity_status = "vigente".to_string();
    rec_text.validity_checked_at = Some(ts(1_766_188_800));

    let mut rec_cancel = sample_record(
        "STJ",
        "sumula",
        "Súmula 200",
        "Enunciado sujeito a cancelamento",
        "Texto da Súmula 200.",
        "https://scon.stj.jus.br/SCON/sumstj/toc.jsp?livre=%27200%27.num.",
    );
    rec_cancel.validity_status = "vigente".to_string();
    rec_cancel.validity_checked_at = Some(ts(1_766_188_800));

    let rec_stable = sample_record(
        "STF",
        "sumula",
        "Súmula 473",
        "Autotutela administrativa",
        "A administração pode anular seus próprios atos.",
        "https://portal.stf.jus.br/jurisprudencia/sumariosumulas.asp?base=30&sumula=1970",
    );
    (rec_text, rec_cancel, rec_stable)
}

#[laravel::test]
async fn refresh_detects_text_edits_and_status_cancellations_with_same_record_count(
    _: Application,
) -> laravel::Result<()> {
    let (mut rec_text, mut rec_cancel, rec_stable) = initial_refresh_fixtures();
    let initial = FixtureAuthoritySource::new(vec![rec_text.clone(), rec_cancel.clone(), rec_stable.clone()]);
    let first_report = RefreshLegalAuthorities::run_with_source(&initial)
        .await
        .expect("initial sync");
    assert_eq!(first_report.inserted, 3);
    assert_eq!(first_report.rejected, 0);

    let old_text_sha = compute_text_sha256(&rec_text.enunciado);
    let cancel_sha = compute_text_sha256(&rec_cancel.enunciado);

    rec_text.enunciado = "Texto revisado da Súmula 382 pelo tribunal.".to_string();
    rec_text.retrieved_at = ts(1_766_275_200);
    rec_cancel.validity_status = "cancelada".to_string();
    rec_cancel.validity_checked_at = Some(ts(1_766_275_200));
    rec_cancel.retrieved_at = ts(1_766_275_200);

    let updated = FixtureAuthoritySource::new(vec![rec_text.clone(), rec_cancel, rec_stable]);
    let second_report = RefreshLegalAuthorities::run_with_source(&updated)
        .await
        .expect("second sync");
    assert_eq!(
        (
            second_report.inserted,
            second_report.text_updated,
            second_report.status_updated,
            second_report.both_updated,
            second_report.unchanged,
            second_report.rejected,
        ),
        (0, 1, 1, 0, 1, 0)
    );

    assert_revisions_recorded(&old_text_sha, &rec_text.enunciado, &cancel_sha).await
}

async fn assert_revisions_recorded(old_text_sha: &str, new_text: &str, cancel_sha: &str) -> laravel::Result<()> {
    let text_auth = LegalAuthority::query()
        .filter(LegalAuthority::identifier.eq("Súmula 382"))
        .first_or_fail()
        .await?;
    assert_eq!(text_auth.text_sha256, compute_text_sha256(new_text));

    let cancel_auth = LegalAuthority::query()
        .filter(LegalAuthority::identifier.eq("Súmula 200"))
        .first_or_fail()
        .await?;
    assert_eq!(cancel_auth.validity_status, "cancelada");

    let revisions = LegalAuthorityRevision::query()
        .order_by(LegalAuthorityRevision::id.asc())
        .get()
        .await?;
    assert_eq!(revisions.len(), 2);

    assert_eq!(revisions[0].legal_authority_id, text_auth.id);
    assert_eq!(revisions[0].change_kind, "text_changed");
    assert_eq!(revisions[0].previous_sha256, old_text_sha);
    assert_eq!(revisions[0].new_sha256, compute_text_sha256(new_text));
    assert_eq!(revisions[0].new_enunciado, new_text);

    assert_eq!(revisions[1].legal_authority_id, cancel_auth.id);
    assert_eq!(revisions[1].change_kind, "status_changed");
    assert_eq!(revisions[1].previous_status, "vigente");
    assert_eq!(revisions[1].new_status, "cancelada");
    assert_eq!(revisions[1].previous_sha256, cancel_sha);
    assert_eq!(revisions[1].new_sha256, cancel_sha);
    Ok(())
}

#[laravel::test]
async fn disabled_refresh_job_is_safe_noop(_: Application) -> laravel::Result<()> {
    RefreshLegalAuthorities.handle().await?;
    let count = LegalAuthority::query().count().await?;
    assert_eq!(count, 0);
    Ok(())
}

#[laravel::test]
async fn refresh_detects_both_text_and_superada_status_and_revisions_are_immutable(
    _: Application,
) -> laravel::Result<()> {
    let mut rec = sample_record(
        "STF",
        "sumula",
        "Súmula 473",
        "Autotutela administrativa",
        "Texto inicial da Súmula 473.",
        "https://portal.stf.jus.br/jurisprudencia/sumariosumulas.asp?base=30&sumula=1970",
    );
    rec.validity_status = "vigente".to_string();
    rec.validity_checked_at = Some(ts(1_766_188_800));
    let first = RefreshLegalAuthorities::run_with_source(&FixtureAuthoritySource::new(vec![rec.clone()]))
        .await
        .expect("initial sync");
    assert_eq!(first.inserted, 1);

    rec.enunciado = "Texto alterado com superação registrada pelo tribunal.".to_string();
    rec.validity_status = "superada".to_string();
    rec.validity_checked_at = Some(ts(1_766_275_200));
    rec.retrieved_at = ts(1_766_275_200);
    let second = RefreshLegalAuthorities::run_with_source(&FixtureAuthoritySource::new(vec![rec]))
        .await
        .expect("second sync");
    assert_eq!(second.both_updated, 1);

    assert_both_revision_and_immutability().await
}

async fn assert_both_revision_and_immutability() -> laravel::Result<()> {
    let rev = LegalAuthorityRevision::query().first_or_fail().await?;
    assert_eq!(rev.change_kind, "both");
    assert_eq!(rev.previous_status, "vigente");
    assert_eq!(rev.new_status, "superada");

    let rev_id = rev.id;
    let update_attempt =
        db::query!("UPDATE legal_authority_revisions SET change_kind = 'text_changed' WHERE id = {rev_id}")
            .statement()
            .await;
    assert!(
        update_attempt.is_err(),
        "BEFORE UPDATE trigger must reject updates to legal_authority_revisions"
    );
    Ok(())
}
