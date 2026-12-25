//! The invoice of the client has the data of its firm, and nothing else names a firm (#495).

use laravel::model::update;

use super::*;
use crate::common::finance::category;
use crate::common::pdf::fake_renderer;

#[laravel::test]
async fn the_client_pdf_names_only_the_firm_that_issued_it(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, client, case) = setup().await?;
    update!(firm {
        name: "Moura & Tavares Advocacia",
        oab_registration: Some("OAB/RJ 54321".to_owned()),
        address: Some("Rua Jatobá, 4321, Niterói/RJ".to_owned()),
        phone: Some("(21) 97777-6666".to_owned())
    })
    .await?;
    let category = category(firm.id, "honorarios_contratuais").await?;
    let (invoice, _) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-06-01",
        "2027-06-01",
        35_000,
    )
    .await?;
    let renderer = fake_renderer(&app);
    app.get(format!("/erp/financeiro/faturamento/{invoice}/cliente.pdf"))
        .acting_as(&admin)
        .await
        .assert_ok();
    let page = &renderer.pages()[0];
    let page = format!("{} {}", page.title, page.html).to_lowercase();
    for word in ["moura", "54321", "jatob", "97777"] {
        assert!(page.contains(word), "{word}");
    }
    for word in ["gammaro", "ibirapuera", "97272", "placeholder", "0000-0000"] {
        assert!(!page.contains(word), "{word}");
    }
    Ok(())
}
