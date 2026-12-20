use app::config::services::FederalLegislation;
use app::services::federal_legislation::{
    FederalLegislationSource, LegislationError, OfficialHttpLegislationSource, TextQualityIssue,
    fetch_norms_from_loopback_for_test, fetch_norms_from_url, sync_from_records, validate_article_text_quality,
    validate_norm_import, validate_official_legislation_url,
};
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::sample_norm;

#[test]
fn quality_gate_rejects_replacement_char_mojibake_control_hyphenation_and_truncation() {
    let err_fffd = validate_article_text_quality("Texto com \u{FFFD} corrompido.", "Texto com \u{FFFD} corrompido.");
    assert!(matches!(err_fffd, Err(TextQualityIssue::ReplacementChar { .. })));

    let err_mojibake_c = validate_article_text_quality("AplicaÃ§Ã£o da lei federal.", "AplicaÃ§Ã£o da lei federal.");
    assert!(matches!(err_mojibake_c, Err(TextQualityIssue::Mojibake { .. })));

    let err_mojibake_a = validate_article_text_quality("NÃ£o se aplica ao caso.", "NÃ£o se aplica ao caso.");
    assert!(matches!(err_mojibake_a, Err(TextQualityIssue::Mojibake { .. })));

    let err_ctrl =
        validate_article_text_quality("Texto com controle \x07 inválido.", "Texto com controle \x07 inválido.");
    assert!(matches!(err_ctrl, Err(TextQualityIssue::ControlChar { .. })));

    let err_hyphen = validate_article_text_quality(
        "Na contagem de pro-\ncesso judicial.",
        "Na contagem de pro-\ncesso judicial.",
    );
    assert!(matches!(err_hyphen, Err(TextQualityIssue::BrokenHyphenation { .. })));

    let err_noise = validate_article_text_quality("A r t i g o primeiro da lei.", "A r t i g o primeiro da lei.");
    assert!(matches!(err_noise, Err(TextQualityIssue::IsolatedLetterNoise { .. })));

    let err_short = validate_article_text_quality("Curto.", "Curto.");
    assert!(matches!(err_short, Err(TextQualityIssue::EmptyOrTruncated { .. })));
}

#[test]
fn quality_gate_rejects_c1_control_expanded_mojibake_and_crlf_hyphenation() {
    let err_c1 = validate_article_text_quality("Texto com C1 \u{0085} inválido.", "Texto com C1 \u{0085} inválido.");
    assert!(matches!(
        err_c1,
        Err(TextQualityIssue::ControlChar { codepoint: 0x85, .. })
    ));

    let err_del = validate_article_text_quality("Texto com DEL \x7f inválido.", "Texto com DEL \x7f inválido.");
    assert!(matches!(
        err_del,
        Err(TextQualityIssue::ControlChar { codepoint: 0x7F, .. })
    ));

    let err_mojibake_e = validate_article_text_quality("CompetÃªncia privativa.", "CompetÃªncia privativa.");
    assert!(matches!(err_mojibake_e, Err(TextQualityIssue::Mojibake { .. })));

    let err_mojibake_cap = validate_article_text_quality("SEÃ‡ÃƒO primeira da lei.", "SEÃ‡ÃƒO primeira da lei.");
    assert!(matches!(err_mojibake_cap, Err(TextQualityIssue::Mojibake { .. })));

    let err_crlf_hyphen = validate_article_text_quality(
        "Na contagem de pro-\r\ncesso judicial.",
        "Na contagem de pro-\r\ncesso judicial.",
    );
    assert!(matches!(
        err_crlf_hyphen,
        Err(TextQualityIssue::BrokenHyphenation { .. })
    ));
}

#[test]
fn provenance_accepts_official_hosts_and_rejects_untrusted_urls() {
    for good in [
        "https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2018/lei/l13709.htm",
        "https://legislacao.planalto.gov.br/legisla/legislacao.nsf/Viw_Identificacao/lei%2013.709-2018",
        "https://www.lexml.gov.br/urn/urn:lex:br:federal:lei:2018-08-14;13709",
        "https://normas.leg.br/?urn=urn:lex:br:federal:lei:2018-08-14;13709",
    ] {
        assert!(
            validate_official_legislation_url(good).is_ok(),
            "expected official URL: {good}"
        );
    }

    for bad in [
        "http://www.planalto.gov.br/ccivil_03/leis/l8906.htm",
        "https://github.com/ctresb/leis/blob/main/cpc.txt",
        "https://jusbrasil.com.br/legislacao/13709",
        "https://127.0.0.1/l13709.htm",
        "https://user:pass@www.planalto.gov.br/l13709.htm",
        "https://www.planalto.gov.br:8443/l13709.htm",
        "https://www.planalto.gov.br\\@evil.example/l13709.htm",
    ] {
        assert!(
            matches!(
                validate_official_legislation_url(bad),
                Err(LegislationError::UntrustedSourceUrl(_))
            ),
            "expected UntrustedSourceUrl for {bad}"
        );
    }
}

#[test]
fn provenance_rejects_vigente_without_validity_checked_at() {
    let mut unverified = sample_norm(
        "urn:lex:br:federal:lei:2020-01-01;99999",
        "Lei 99.999/2020",
        "99.999",
        2020,
        "https://www.planalto.gov.br/ccivil_03/leis/l99999.htm",
    );
    unverified.validity_status = "vigente".to_string();
    unverified.validity_checked_at = None;
    assert!(matches!(
        validate_norm_import(&unverified),
        Err(LegislationError::UnverifiedVigente)
    ));
}

#[laravel::test]
async fn sync_counts_quality_and_provenance_rejections_and_http_source_stays_offline(
    _: Application,
) -> laravel::Result<()> {
    let mut bad_ocr = sample_norm(
        "urn:lex:br:federal:lei:2020-01-01;88881",
        "Lei 88.881/2020",
        "88.881",
        2020,
        "https://www.planalto.gov.br/ccivil_03/leis/l88881.htm",
    );
    bad_ocr.articles[0].caput = "Texto com proteÃ§Ã£o de dados corrompido.".to_string();
    bad_ocr.articles[0].full_text = bad_ocr.articles[0].caput.clone();

    let bad_host = sample_norm(
        "urn:lex:br:federal:lei:2020-01-01;88882",
        "Lei 88.882/2020",
        "88.882",
        2020,
        "https://github.com/ctresb/leis/raw/main/l88882.txt",
    );

    let report = sync_from_records(&[bad_ocr, bad_host]).await.expect("sync report");
    assert_eq!(report.norms_inserted, 0);
    assert_eq!(report.rejected_quality, 1);
    assert_eq!(report.rejected_provenance, 1);

    let http_source = OfficialHttpLegislationSource::from_config(
        &FederalLegislation { sync_enabled: true },
        vec!["https://www.planalto.gov.br/api/normas.json".to_string()],
    );
    assert!(matches!(http_source.fetch().await, Err(LegislationError::SyncDisabled)));
    assert!(matches!(
        fetch_norms_from_url("https://www.planalto.gov.br/api/normas.json").await,
        Err(LegislationError::SyncDisabled)
    ));
    Ok(())
}

#[tokio::test]
async fn official_http_legislation_source_blocks_302_redirects_offline() {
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

    let url = format!("http://{addr}/normas.json");
    let result = fetch_norms_from_loopback_for_test(&url).await;
    server.await.expect("local server task");
    assert!(
        matches!(result, Err(LegislationError::RedirectBlocked(_))),
        "expected RedirectBlocked, got {result:?}"
    );
}
