use app::models::{Contact, DataSubjectRequest};
use app::services::lgpd_requests::{self, zip};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::{LgpdFixture, setup_fixture};

fn assert_zip_entry_names_rejected() {
    // ZIP entry name validation.
    assert!(zip::build_zip(&[("", b"x")]).is_err());
    assert!(zip::build_zip(&[("../evil.txt", b"x")]).is_err());
    assert!(zip::build_zip(&[("a/b.txt", b"x")]).is_err());
    assert!(zip::build_zip(&[(r"a\b.txt", b"x")]).is_err());
}

async fn cancelled_terminal_requests(
    f: &LgpdFixture,
    contact: &Contact,
) -> laravel::Result<(DataSubjectRequest, DataSubjectRequest)> {
    // Terminal guards on record_correction and execute_consent_revocation.
    let corr = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "correcao").await?;
    let corr =
        lgpd_requests::update_status(f.firm_a.id, corr.id, f.admin_a.id, corr.revision, "cancelada", None).await?;
    assert!(
        lgpd_requests::record_correction(
            f.firm_a.id,
            corr.id,
            f.admin_a.id,
            corr.revision,
            Some("X"),
            None,
            None,
            ""
        )
        .await
        .is_err()
    );

    let rev = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "revogacao_consentimento").await?;
    let rev = lgpd_requests::update_status(f.firm_a.id, rev.id, f.admin_a.id, rev.revision, "cancelada", None).await?;
    assert!(
        lgpd_requests::execute_consent_revocation(f.firm_a.id, rev.id, f.admin_a.id, rev.revision)
            .await
            .is_err()
    );
    Ok((corr, rev))
}

async fn backdate_and_add_open_request(
    f: &LgpdFixture,
    contact: &Contact,
    corr: &DataSubjectRequest,
    rev: &DataSubjectRequest,
) -> laravel::Result<DataSubjectRequest> {
    // Pseudonymization boundary using (created_at AT TIME ZONE 'America/Sao_Paulo')::date < cutoff:
    // Set created_at on `corr` to 2020-01-10 02:00 UTC (2020-01-09 23:00 America/Sao_Paulo)
    // and on `rev` to 2020-01-10 04:00 UTC (2020-01-10 01:00 America/Sao_Paulo).
    // With today = 2025-01-10, cutoff is 2020-01-10, so `corr` (2020-01-09 SP) IS pseudonymized
    // and `rev` (2020-01-10 SP) is NOT pseudonymized.
    db::query!("UPDATE data_subject_requests SET created_at = '2020-01-10T02:00:00Z' WHERE id = {corr.id}")
        .update()
        .await?;
    db::query!("UPDATE data_subject_requests SET created_at = '2020-01-10T04:00:00Z' WHERE id = {rev.id}")
        .update()
        .await?;

    // A request that is still open is never pseudonymized, however old.
    let open = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "portabilidade").await?;
    assert_eq!(open.status, "recebida");
    db::query!("UPDATE data_subject_requests SET created_at = '2019-01-01T12:00:00Z' WHERE id = {open.id}")
        .update()
        .await?;
    Ok(open)
}

async fn assert_purge_boundary(
    corr: &DataSubjectRequest,
    rev: &DataSubjectRequest,
    open: &DataSubjectRequest,
) -> laravel::Result<()> {
    let today: laravel::time::civil::Date = "2025-01-10".parse().expect("date");
    let count = lgpd_requests::purge_expired(today).await?;
    assert_eq!(count, 1);
    assert!(
        DataSubjectRequest::find_or_fail(open.id)
            .await?
            .pseudonymized_at
            .is_none()
    );
    assert!(
        DataSubjectRequest::find_or_fail(corr.id)
            .await?
            .pseudonymized_at
            .is_some()
    );
    assert!(
        DataSubjectRequest::find_or_fail(rev.id)
            .await?
            .pseudonymized_at
            .is_none()
    );
    Ok(())
}

#[laravel::test]
async fn pseudonymization_cutoff_boundary_and_zip_validation_and_terminal_guards(
    _: Application,
) -> laravel::Result<()> {
    assert_zip_entry_names_rejected();

    let f = setup_fixture().await?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Boundary Titular",
        email: Some("boundary@exemplo.com.br".to_string()),
    })
    .await?;

    let (corr, rev) = cancelled_terminal_requests(&f, &contact).await?;
    let open = backdate_and_add_open_request(&f, &contact, &corr, &rev).await?;
    assert_purge_boundary(&corr, &rev, &open).await?;

    Ok(())
}
