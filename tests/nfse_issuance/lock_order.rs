//! Every NFS-e transaction takes its locks in one order, `firms` -> `invoices` -> `nfse_documents` (#459).
//!
//! The usual test connection cannot show it: every task of a test shares one transaction, which never waits
//! for itself. Here the fixtures are committed and a second connection holds the first lock. Postgres then
//! says who waits for whom, so nothing depends on a pause.

use std::sync::Arc;
use std::time::Duration;

use app::models::User;
use app::services::invoicing;
use app::services::nfse::{
    self, AttemptRef, FakeNfseProvider, NfseEnvironment, NfseTransportError, QueryDpsOutcome,
    install_test_provider_for_firm,
};
use laravel::db::{self, Connection, Transaction};
use laravel::testing::prelude::*;

use super::fixtures::{COMPETENCE, SERVICE_CENTS, national_fixture};
use super::hardening::insert_stale_doc;
use super::lifecycle_and_http::{
    NfseFixture, TAKER_CNPJ, TEST_CNPJ, current_confirmation, emit_test_invoice_with_opts,
};
use super::recheck2_fixes::enable_prod;

/// Makes the rows written so far visible to other connections and frees their locks. The test database is
/// rebuilt for the next test, because its marker row was committed too. The savepoint is the one the
/// framework expects at its next checkout of this connection.
async fn commit_fixtures() -> laravel::Result<()> {
    db::default_connection()?
        .query("COMMIT AND CHAIN; SAVEPOINT laravel_checkout")
        .unprepared()
        .await?;
    Ok(())
}

async fn service_connection_pid() -> laravel::Result<i32> {
    Ok(db::query!("SELECT pg_backend_pid()")
        .scalar::<i32>()
        .await?
        .expect("connection id"))
}

/// Longer than any wait here needs, so a lock that is never freed fails the test instead of blocking it.
const PATIENCE: Duration = Duration::from_secs(30);

const BLOCKED_BY_ME: &str = "SELECT pg_backend_pid() = ANY(pg_blocking_pids($1))";

/// Returns once Postgres reports that the service's connection waits for a lock this transaction holds.
async fn until_blocked(holder: &mut Transaction<'_>, service_pid: i32) -> laravel::Result<()> {
    let blocked = async {
        loop {
            let waiting = holder.query(BLOCKED_BY_ME).bind(service_pid).scalar::<bool>().await?;
            if waiting == Some(true) {
                return laravel::Result::Ok(());
            }
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(PATIENCE, blocked)
        .await
        .expect("the service must wait for the lock that is held")
}

const FIRM: &str = "SELECT id FROM firms WHERE id = $1 FOR UPDATE";
const FREE_INVOICE: &str = "SELECT id FROM invoices WHERE id = $1 FOR UPDATE NOWAIT";
const INVOICE: &str = "SELECT id FROM invoices WHERE id = $1 FOR UPDATE";
const DOCUMENT: &str = "SELECT id FROM nfse_documents WHERE id = $1 FOR UPDATE";
/// What Postgres takes on the certificate when a document names it.
const NAMED_CERTIFICATE: &str = "SELECT id FROM firm_certificates WHERE id = $1 FOR KEY SHARE NOWAIT";
const FREE_DOCUMENT: &str = "SELECT id FROM nfse_documents WHERE id = $1 FOR UPDATE NOWAIT";

type Lock = (&'static str, i64);

/// Holds the first lock, starts the service, waits until it is blocked, and proves that it does not hold
/// the next lock already. With the wrong order that lock is taken, and the two could wait for each other.
async fn waits_before_the_next_lock<T, S>(name: &str, first: Lock, next: Lock, service: S) -> laravel::Result<T>
where
    T: Send + 'static,
    S: Future<Output = laravel::Result<T>> + Send + 'static,
{
    commit_fixtures().await?;
    let pid = service_connection_pid().await?;
    let mut holder = db::default_connection()?.outside_transaction().begin().await?;
    holder.query(first.0).bind(first.1).scalar::<i64>().await?;
    let running = laravel::task::spawn(service);
    until_blocked(&mut holder, pid).await?;
    let free = holder.query(next.0).bind(next.1).scalar::<i64>().await;
    // The second connection is inside a test transaction too, so committing would only release a savepoint
    // and keep the lock. Rolling the savepoint back frees it.
    holder.rollback().await?;
    let finished = tokio::time::timeout(PATIENCE, running).await;
    assert!(free.is_ok(), "{name} took the second lock before the first: {free:?}");
    finished
        .expect("the service must go on once the lock is free")
        .expect("service task")
}

#[laravel::test]
async fn nfse_transactions_take_their_locks_in_one_order(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));

    invoice_cancellation_and_manual_record_start_at_the_firm(&fx).await?;
    discard_and_close_start_at_the_firm(&fx).await?;
    let doc_id = claim_starts_at_the_firm(&fx, &fake).await?;
    finalizing_locks_the_invoice_before_the_document(&fx, &fake, doc_id).await?;
    rotating_keys_leaves_certificates_free_to_be_named(&fx, doc_id).await
}

/// The rotation has the certificates and waits for a document. A claim that holds this document can still name
/// another certificate, so the two never wait for each other.
async fn rotating_keys_leaves_certificates_free_to_be_named(fx: &NfseFixture, doc_id: i64) -> laravel::Result<()> {
    let locks = ((DOCUMENT, doc_id), (NAMED_CERTIFICATE, fx.cert_id));
    waits_before_the_next_lock("rotating", locks.0, locks.1, nfse::rotate_encrypted_fields()).await?;
    Ok(())
}

/// A second connection. Not a `Transaction`: its commit would only release a savepoint, so no other connection would
/// ever see what it wrote.
fn writer() -> laravel::Result<Connection> {
    Ok(db::default_connection()?.outside_transaction())
}

/// Holds the invoice until the writer commits.
async fn write_a_manual_number(invoice_id: i64) -> laravel::Result<()> {
    writer()?.query(INVOICE).bind(invoice_id).scalar::<i64>().await?;
    writer()?
        .query("SELECT set_config('actaz.invoice_nsfe_write','on',true)")
        .statement()
        .await?;
    writer()?
        .query("UPDATE invoices SET nsfe_number = 'MANUAL-RACE', nsfe_issued_on = '2027-03-05' WHERE id = $1")
        .bind(invoice_id)
        .update()
        .await?;
    Ok(())
}

async fn commit_once_blocked(service_pid: i32) -> laravel::Result<()> {
    let blocked = async {
        loop {
            let waiting = writer()?.query(BLOCKED_BY_ME).bind(service_pid).scalar::<bool>();
            if waiting.await? == Some(true) {
                return Ok::<_, laravel::Error>(());
            }
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(PATIENCE, blocked)
        .await
        .expect("the claim must wait for the invoice")?;
    writer()?
        .query("COMMIT AND CHAIN; SAVEPOINT laravel_checkout")
        .unprepared()
        .await?;
    Ok(())
}

/// The preview passed and the claim already waits for the invoice when a person's manual registration is committed.
/// The claim must see it (B2).
#[laravel::test]
async fn a_claim_sees_a_manual_note_committed_while_it_waited(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    commit_fixtures().await?;
    let service_pid = service_connection_pid().await?;
    write_a_manual_number(fx.invoice_id).await?;

    let (firm_id, invoice_id, admin, provider) = (fx.firm.id, fx.invoice_id, fx.admin.clone(), fake.clone());
    let issue =
        laravel::task::spawn(
            async move { nfse::issue_for_invoice(firm_id, invoice_id, &admin, &confirm, &provider).await },
        );
    commit_once_blocked(service_pid).await?;

    let refused = issue
        .await
        .expect("issuing task")
        .expect_err("the invoice has a note already");
    assert!(
        refused.to_string().contains("já possui uma NFS-e registrada"),
        "{refused}"
    );
    assert!(fake.recorded_emits().is_empty());
    Ok(())
}

async fn another_invoice(fx: &NfseFixture) -> laravel::Result<i64> {
    emit_test_invoice_with_opts(fx.firm.id, fx.admin.id, COMPETENCE, false).await
}

async fn invoice_cancellation_and_manual_record_start_at_the_firm(fx: &NfseFixture) -> laravel::Result<()> {
    let (firm_id, admin_id) = (fx.firm.id, fx.admin.id);
    let (cancelled, recorded) = (another_invoice(fx).await?, another_invoice(fx).await?);
    let cancel = async move { invoicing::cancel(firm_id, cancelled, "Fatura em duplicidade", admin_id).await };
    waits_before_the_next_lock("cancelling", (FIRM, firm_id), (FREE_INVOICE, cancelled), cancel).await?;

    let record = async move {
        invoicing::update_nsfe(firm_id, recorded, Some("MANUAL-9"), Some("2026-12-22"), None, admin_id).await
    };
    waits_before_the_next_lock("recording", (FIRM, firm_id), (FREE_INVOICE, recorded), record).await?;
    Ok(())
}

async fn document_of(invoice_id: i64) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT id FROM nfse_documents WHERE invoice_id = {invoice_id}")
            .scalar::<i64>()
            .await?
            .expect("document"),
    )
}

async fn discard_and_close_start_at_the_firm(fx: &NfseFixture) -> laravel::Result<()> {
    let (firm, firm_id, admin): (_, _, User) = (fx.firm.clone(), fx.firm.id, fx.admin.clone());
    let (prepared, missing) = (another_invoice(fx).await?, another_invoice(fx).await?);
    insert_stale_doc(firm_id, prepared, "producao", "preparada", 901, "DPS-LOCK-901").await?;
    insert_stale_doc(firm_id, missing, "producao", "nao_localizada", 902, "DPS-LOCK-902").await?;
    db::query!("UPDATE nfse_documents SET not_found_confirmed_at = NOW() WHERE invoice_id = {missing}")
        .update()
        .await?;
    let attempt = async |invoice_id| -> laravel::Result<AttemptRef> {
        let document_id = document_of(invoice_id).await?;
        Ok(AttemptRef {
            firm_id,
            invoice_id,
            document_id,
        })
    };
    let (to_discard, to_close, actor) = (attempt(prepared).await?, attempt(missing).await?, admin.clone());
    let discard = async move { nfse::discard_prepared(to_discard, &actor).await };
    waits_before_the_next_lock("discarding", (FIRM, firm_id), (FREE_INVOICE, prepared), discard).await?;

    let close =
        async move { nfse::close_attempt(&firm, to_close, "Conferido no portal, sem nota.", true, &admin).await };
    waits_before_the_next_lock("closing", (FIRM, firm_id), (FREE_INVOICE, missing), close).await?;
    Ok(())
}

async fn claim_starts_at_the_firm(fx: &NfseFixture, fake: &FakeNfseProvider) -> laravel::Result<i64> {
    let (firm_id, invoice_id, admin) = (fx.firm.id, fx.invoice_id, fx.admin.clone());
    let confirm = current_confirmation(firm_id, invoice_id).await?;
    fake.push_emit(Err(NfseTransportError::Timeout));
    let provider = fake.clone();
    let issue = async move { nfse::issue_for_invoice(firm_id, invoice_id, &admin, &confirm, &provider).await };
    let doc = waits_before_the_next_lock("claiming", (FIRM, firm_id), (FREE_INVOICE, invoice_id), issue).await?;
    assert_eq!(doc.status, "incerta");
    Ok(doc.id)
}

/// A lookup writes the document before it leaves, in a transaction of its own. On this connection that one ends
/// only when the fixtures are committed, so the answer is held until then.
async fn finalizing_locks_the_invoice_before_the_document(
    fx: &NfseFixture,
    fake: &FakeNfseProvider,
    doc_id: i64,
) -> laravel::Result<()> {
    let (firm_id, invoice_id, admin) = (fx.firm.id, fx.invoice_id, fx.admin.clone());
    let dps_id = nfse::latest_documents_by_invoice(firm_id).await?[&invoice_id]
        .dps_id
        .clone();
    let now = laravel::now().timestamp();
    let environment = NfseEnvironment::Producao;
    let note = FakeNfseProvider::sample_authorized_for_env(
        environment,
        &dps_id,
        "20268888",
        TEST_CNPJ,
        TAKER_CNPJ,
        SERVICE_CENTS,
        now,
    );
    fake.push_query(Ok(QueryDpsOutcome::Found(note)));
    let look_up = async move { nfse::reconcile_uncertain(firm_id, invoice_id, &admin).await };
    let held = fake.hold_next_query();
    let running = laravel::task::spawn(look_up);
    tokio::time::timeout(PATIENCE, held.left())
        .await
        .expect("the lookup must leave");
    let finalize = async move {
        held.answer().await;
        running.await.expect("lookup task")
    };
    let locks = ((INVOICE, invoice_id), (FREE_DOCUMENT, doc_id));
    let doc = waits_before_the_next_lock("finalizing", locks.0, locks.1, finalize).await?;
    assert_eq!(doc.status, "autorizada");
    assert!(!doc.invoice_out_of_sync);
    Ok(())
}
