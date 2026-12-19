use app::services::connectors::{
    ConnectorError, ConnectorHttpMethod, ConnectorHttpRequest, ConnectorTransport, ReqwestConnectorTransport,
    is_allowed_redirect_host, validate_redirect_target,
};

/// Allowlisted Microsoft hosts pass, and same-origin redirects are flagged for Authorization handling.
fn assert_allowlisted_redirects_pass() {
    // Allowlisted Microsoft hosts pass and detect cross-origin for Authorization stripping
    let (url, same) = validate_redirect_target(
        "https://graph.microsoft.com/v1.0/drives/d1/items/i1/content",
        "https://public.bn.files.1drv.com/y4m_preauth",
        0,
    )
    .expect("1drv.com should be allowed");
    assert_eq!(url, "https://public.bn.files.1drv.com/y4m_preauth");
    assert!(!same);

    for host in [
        "tenant.sharepoint.com",
        "cdn.onedrive.com",
        "files.microsoftpersonalcontent.com",
        "dl.office.net",
        "eastus.svc.ms",
        "graph.microsoft.com",
    ] {
        assert!(is_allowed_redirect_host(host), "expected {host} to be allowed");
    }

    // Same-origin redirect keeps same=true
    let (_, same_origin) = validate_redirect_target(
        "https://graph.microsoft.com/v1.0/a",
        "https://graph.microsoft.com/v1.0/b",
        1,
    )
    .expect("same origin allowed");
    assert!(same_origin);
}

/// At most three redirect hops are allowed, and HTTP downgrades are rejected.
fn assert_hop_limit_and_downgrade_rejected() {
    // Max 3 hops enforced (hop 0, 1, 2 allowed; hop 3 rejected)
    assert!(matches!(
        validate_redirect_target("https://graph.microsoft.com/a", "https://tenant.sharepoint.com/b", 3),
        Err(ConnectorError::Transport(_))
    ));

    // HTTP downgrade rejected
    assert!(validate_redirect_target("https://graph.microsoft.com/a", "http://tenant.sharepoint.com/b", 0).is_err());
}

/// IP literals, loopback, link-local, private/internal, and unallowlisted hosts are rejected.
fn assert_private_and_unlisted_targets_rejected() {
    for bad in [
        "https://127.0.0.1/secret",
        "https://169.254.169.254/latest/meta-data",
        "https://10.0.0.1/admin",
        "https://[::1]/secret",
        "https://localhost/secret",
        "https://evil.localhost/secret",
        "https://internal.local/secret",
        "https://metadata.internal/secret",
        "https://intranet/secret",
        "https://sharepoint.com/bare",
        "https://evil.example.com/steal",
    ] {
        assert!(
            validate_redirect_target("https://graph.microsoft.com/v1.0/item", bad, 0).is_err(),
            "expected {bad} to be rejected"
        );
    }
}

#[test]
fn redirect_policy_enforces_https_allowlist_hops_and_blocks_private_hosts() {
    assert_allowlisted_redirects_pass();
    assert_hop_limit_and_downgrade_rejected();
    assert_private_and_unlisted_targets_rejected();
}

#[tokio::test]
async fn reqwest_transport_streams_chunks_and_aborts_before_reading_full_body() {
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");

    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("accept");
        // Chunked response with no Content-Length; first two chunks total 1024 bytes, exceeding limit 512.
        // Server then waits on done_rx without sending the terminating chunk, proving client aborts early.
        let header = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
        socket.write_all(header.as_bytes()).await.expect("write header");
        let chunk = format!("200\r\n{}\r\n", "a".repeat(512));
        socket.write_all(chunk.as_bytes()).await.expect("write chunk 1");
        let _ = socket.write_all(chunk.as_bytes()).await;
        let _ = done_rx.await;
    });

    let transport = ReqwestConnectorTransport;
    let res = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        transport.send(ConnectorHttpRequest {
            method: ConnectorHttpMethod::Get,
            url: format!("http://{addr}/stream"),
            headers: Vec::new(),
            form_body: None,
            max_response_bytes: 512,
        }),
    )
    .await
    .expect("must abort without waiting for EOF");

    assert_eq!(res.expect_err("must reject oversized stream"), ConnectorError::TooLarge);
    let _ = done_tx.send(());
    let _ = server.await;
}
