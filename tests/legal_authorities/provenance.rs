use app::config::services::LegalAuthorities;
use app::services::legal_authorities::{
    AuthorityError, LegalAuthoritySource, OfficialHttpAuthoritySource, compute_text_sha256, fetch_records_from_url,
    sync_from_records, validate_authority_input, validate_official_source_url, validate_official_source_url_for_court,
};
use laravel::db;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::{sample_record, ts};

#[test]
fn official_host_allowlist_rejects_untrusted_and_non_https_urls() {
    let allowed = [
        "https://portal.stf.jus.br/jurisprudencia/sumariosumulas.asp?base=26&sumula=1227",
        "https://jurisprudencia.stf.jus.br/pages/search",
        "https://www.stf.jus.br/portal/cms/verTexto.asp",
        "https://scon.stj.jus.br/SCON/sumstj/toc.jsp",
        "https://processo.stj.jus.br/repetitivos/temas_repetitivos/pesquisa.jsp",
        "https://www.stj.jus.br/sites/portalp/Inicio",
    ];
    for url in allowed {
        assert!(validate_official_source_url(url).is_ok(), "should allow {url}");
    }

    let rejected = [
        "http://portal.stf.jus.br/jurisprudencia/sumula",
        "https://huggingface.co/datasets/dvellame/sumulas",
        "https://github.com/advocacia-aberta/sumulas",
        "https://127.0.0.1/sumulas",
        "https://[::1]/sumulas",
        "https://user:pass@portal.stf.jus.br/sumulas",
        "https://portal.stf.jus.br.evil.example/sumulas",
        "https://portal.stf.jus.br:8443/sumulas",
        "",
    ];
    for url in rejected {
        assert!(
            matches!(
                validate_official_source_url(url),
                Err(AuthorityError::UntrustedSourceUrl(_))
            ),
            "should reject {url}"
        );
    }
}

#[test]
fn provenance_rejects_missing_fields_and_hash_mismatch() {
    let mut missing_edition = sample_record(
        "STJ",
        "sumula",
        "Súmula 297",
        "CDC e bancos",
        "O CDC é aplicável às instituições financeiras.",
        "https://scon.stj.jus.br/SCON/sumstj/toc.jsp",
    );
    missing_edition.edition = "   ".to_string();
    assert!(matches!(
        validate_authority_input(&missing_edition),
        Err(AuthorityError::InvalidField("edition", _))
    ));

    let mut bad_hash = sample_record(
        "STJ",
        "sumula",
        "Súmula 297",
        "CDC e bancos",
        "O CDC é aplicável às instituições financeiras.",
        "https://scon.stj.jus.br/SCON/sumstj/toc.jsp",
    );
    bad_hash.text_sha256 = Some("0".repeat(64));
    assert!(matches!(
        validate_authority_input(&bad_hash),
        Err(AuthorityError::HashMismatch { .. })
    ));
}

#[test]
fn provenance_rejects_unchecked_vigente_and_accepts_checked_vigente() {
    let mut unchecked_vigente = sample_record(
        "STJ",
        "sumula",
        "Súmula 297",
        "CDC e bancos",
        "O CDC é aplicável às instituições financeiras.",
        "https://scon.stj.jus.br/SCON/sumstj/toc.jsp",
    );
    unchecked_vigente.validity_status = "vigente".to_string();
    unchecked_vigente.validity_checked_at = None;
    assert!(matches!(
        validate_authority_input(&unchecked_vigente),
        Err(AuthorityError::UnverifiedVigente)
    ));

    unchecked_vigente.validity_checked_at = Some(ts(1_766_188_900));
    let valid = validate_authority_input(&unchecked_vigente).expect("checked vigente is valid");
    assert_eq!(valid.text_sha256, compute_text_sha256(&unchecked_vigente.enunciado));
}

#[laravel::test]
async fn db_check_constraints_reject_unverified_vigente_and_empty_provenance(_: Application) -> laravel::Result<()> {
    let sha = compute_text_sha256("Enunciado de teste");
    let unverified_insert = db::query!(
        "INSERT INTO legal_authorities (
            court, kind, identifier, title, enunciado, source_url, edition,
            published_on, validity_status, validity_checked_at, retrieved_at, text_sha256
         ) VALUES (
            'STJ', 'sumula', 'Súmula 9999', 'Teste', 'Enunciado de teste',
            'https://scon.stj.jus.br/SCON/sumstj/toc.jsp', 'DJe 01/01/2025',
            DATE '2025-01-01', 'vigente', NULL, NOW(), {sha}
         )"
    )
    .statement()
    .await;
    assert!(
        unverified_insert.is_err(),
        "DB CHECK must reject vigente without validity_checked_at"
    );

    let short_hash_insert = db::query!(
        "INSERT INTO legal_authorities (
            court, kind, identifier, title, enunciado, source_url, edition,
            published_on, validity_status, validity_checked_at, retrieved_at, text_sha256
         ) VALUES (
            'STJ', 'sumula', 'Súmula 9998', 'Teste', 'Enunciado de teste',
            'https://scon.stj.jus.br/SCON/sumstj/toc.jsp', 'DJe 01/01/2025',
            DATE '2025-01-01', 'nao_verificada', NULL, NOW(), 'abc'
         )"
    )
    .statement()
    .await;
    assert!(
        short_hash_insert.is_err(),
        "DB CHECK must reject text_sha256 shorter than 64 chars"
    );

    Ok(())
}

#[laravel::test]
async fn sync_rejects_invalid_records_and_http_source_stays_offline_in_tests(_: Application) -> laravel::Result<()> {
    let mut untrusted = sample_record(
        "STF",
        "sumula",
        "Súmula 1",
        "Teste",
        "Texto",
        "https://huggingface.co/datasets/dvellame/test",
    );
    untrusted.validity_status = "nao_verificada".to_string();

    let report = sync_from_records(&[untrusted]).await.expect("sync returns report");
    assert_eq!(report.inserted, 0);
    assert_eq!(report.rejected, 1);

    let http_source = OfficialHttpAuthoritySource::from_config(
        &LegalAuthorities { sync_enabled: true },
        vec!["https://portal.stf.jus.br/api/sumulas.json".to_string()],
    );
    assert!(matches!(http_source.fetch().await, Err(AuthorityError::SyncDisabled)));
    Ok(())
}

#[test]
fn provenance_rejects_cross_court_source_url_mismatch() {
    let stf_with_stj_host = sample_record(
        "STF",
        "sumula",
        "Súmula 473",
        "Autotutela",
        "A administração pode anular seus próprios atos.",
        "https://scon.stj.jus.br/SCON/sumstj/toc.jsp",
    );
    assert!(matches!(
        validate_authority_input(&stf_with_stj_host),
        Err(AuthorityError::UntrustedSourceUrl(_))
    ));
    assert!(matches!(
        validate_official_source_url_for_court("https://scon.stj.jus.br/SCON/sumstj/toc.jsp", "STF"),
        Err(AuthorityError::UntrustedSourceUrl(_))
    ));

    let stj_with_stf_host = sample_record(
        "STJ",
        "sumula",
        "Súmula 297",
        "CDC e bancos",
        "O CDC é aplicável às instituições financeiras.",
        "https://portal.stf.jus.br/jurisprudencia/sumariosumulas.asp",
    );
    assert!(matches!(
        validate_authority_input(&stj_with_stf_host),
        Err(AuthorityError::UntrustedSourceUrl(_))
    ));
}

#[tokio::test]
async fn official_http_source_blocks_3xx_redirects_offline() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind local listener");
    let addr = listener.local_addr().expect("local addr");

    let server = tokio::spawn(async move {
        if let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0u8; 512];
            let _ = stream.read(&mut buf).await;
            let response = b"HTTP/1.1 302 Found\r\nLocation: https://evil.example/\r\nContent-Length: 0\r\n\r\n";
            let _ = stream.write_all(response).await;
            let _ = stream.shutdown().await;
        }
    });

    let url = format!("http://{addr}/sumulas.json");
    let result = fetch_records_from_url(&url).await;
    server.await.expect("local server task");
    assert!(
        matches!(result, Err(AuthorityError::RedirectBlocked(_))),
        "expected RedirectBlocked, got {result:?}"
    );
}
