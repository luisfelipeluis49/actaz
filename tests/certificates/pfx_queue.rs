//! How long a full queue of the certificate reader takes, against the time a court filing has before it leaves
//! (#457). The measured times are printed: `cargo test ... -- --nocapture a_full_queue`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use app::services::certificates::{LoadedA1Certificate, MAX_PFX_WAITERS, PfxOpenGate, SecretBytes};
use app::services::court_filing::departure::PREPARATION_TIMEOUT_SECS;

use super::pfx::fixed_now;
use super::pfx_openssl::export;

const PASSWORD: &str = "fila-2026";

/// Opens the file `times` times at once on a gate of its own and returns when the last one is done. The gate of the
/// process stays free for the other tests.
async fn time_openings(gate: &Arc<PfxOpenGate>, file: &[u8], times: usize) -> Duration {
    let started = Instant::now();
    let mut waiters = tokio::task::JoinSet::new();
    for _ in 0..times {
        let (gate, file) = (gate.clone(), SecretBytes::new(file.to_vec()));
        waiters.spawn(async move {
            let password = SecretBytes::from_string(PASSWORD.to_owned());
            LoadedA1Certificate::open_async_with_gate(&gate, file, password, fixed_now())
                .await
                .is_ok()
        });
    }
    while let Some(opened) = waiters.join_next().await {
        assert!(opened.expect("the opening ran"), "every waiter gets its certificate");
    }
    started.elapsed()
}

#[tokio::test]
async fn a_full_queue_is_served_before_a_filing_runs_out_of_time() {
    let gate = Arc::new(PfxOpenGate::new(MAX_PFX_WAITERS));
    let full_queue = time_openings(&gate, &export(PASSWORD, &[]), MAX_PFX_WAITERS).await;

    // 200,000 iterations for the MAC, the certificates and the key: the most work one file may ask for.
    let slowest_file = export(PASSWORD, &["-iter", "200000"]);
    let gate = Arc::new(PfxOpenGate::new(1));
    let slowest = time_openings(&gate, &slowest_file, 1).await;
    eprintln!("full queue of {MAX_PFX_WAITERS} files: {full_queue:?}; the slowest file allowed: {slowest:?}");

    // One filing opens its certificate twice, so it can meet a full queue twice.
    let limit = Duration::from_secs(PREPARATION_TIMEOUT_SECS);
    assert!(full_queue * 2 < limit, "{full_queue:?} twice is over {limit:?}");
}
