use super::*;

// --- Permissions and firm isolation ------------------------------------------------------------------------------

#[laravel::test]
async fn guests_and_members_without_the_permission_are_kept_out(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;

    app.get("/erp/juridico/domicilio").await.assert_redirect();
    app.get("/erp/juridico/domicilio")
        .acting_as(&w.collaborator)
        .await
        .assert_status(403);
    // The supervised lawyer sees the communications but cannot change the setup.
    app.get("/erp/juridico/domicilio")
        .acting_as(&w.supervised)
        .await
        .assert_inertia()
        .component("Erp/Law/Domicilio/Index")
        .equals("can_manage", false);
    app.put(format!("/erp/juridico/domicilio/{}/monitoramento", w.client.id))
        .acting_as(&w.supervised)
        .json(json!({ "enabled": false }))
        .await
        .assert_status(403);

    Ok(())
}

#[laravel::test]
async fn another_firm_gets_404_for_every_client_and_communication(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.travel_to(instant("2027-03-08T15:00:00Z"));
    w.fake
        .set_items(vec![item("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)]);
    sync(&w, date(2027, 3, 8)).await;
    let c = communication("C-1").await;
    let client_path = format!("/erp/juridico/domicilio/{}", w.client.id);
    let communication_path = format!("/erp/juridico/domicilio/comunicacoes/{}", c.id);

    app.get(&client_path).acting_as(&w.admin_b).await.assert_status(404);
    app.put(format!("{client_path}/credenciais"))
        .acting_as(&w.admin_b)
        .json(json!({ "client_id": "x", "client_secret": "y" }))
        .await
        .assert_status(404);
    app.delete(format!("{client_path}/credenciais"))
        .acting_as(&w.admin_b)
        .await
        .assert_status(404);
    app.get(&communication_path)
        .acting_as(&w.admin_b)
        .await
        .assert_status(404);
    app.post(format!("{communication_path}/abertura"))
        .acting_as(&w.admin_b)
        .json(json!({ "confirmed": true }))
        .await
        .assert_status(404);
    app.get("/erp/juridico/domicilio")
        .acting_as(&w.admin_b)
        .await
        .assert_inertia()
        .has_count("clients", 0)
        .has_count("communications", 0);
    assert_eq!(w.fake.openings(), 0);

    Ok(())
}

// --- J1: checklist and monitoring --------------------------------------------------------------------------------

#[laravel::test]
async fn monitoring_needs_the_complete_checklist(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let client = client_without_checklist(&app, &w).await?;
    let path = format!("/erp/juridico/domicilio/{}", client.id);

    app.put(format!("{path}/monitoramento"))
        .acting_as(&w.admin)
        .json(json!({ "enabled": true }))
        .await
        .assert_invalid(&["enabled"]);
    complete_checklist_and_representation(&app, &w, &path).await;
    enable_monitoring_once_complete(&app, &w, client.id, &path).await?;

    // Clearing an item turns monitoring off.
    app.put(format!("{path}/checklist"))
        .acting_as(&w.admin)
        .json(json!({ "item": "dpa" }))
        .await
        .assert_redirect();
    assert!(!DomicilioClient::find_or_fail(client.id).await?.monitoring_enabled);

    app.assert_database_has(
        "activity_log",
        json!({ "action": "domicilio.admin.checklist_updated", "subject_id": client.id }),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({ "action": "domicilio.admin.monitoring_changed", "subject_id": client.id }),
    )
    .await;

    Ok(())
}

/// A new client company with no checklist; the CNJ-invalid CNPJ is refused first.
async fn client_without_checklist(app: &Application, w: &World) -> laravel::Result<DomicilioClient> {
    let contact = create!(Contact::factory() {
        firm_id: w.firm_a.id,
        contact_type: "client",
    })
    .await?;

    app.post("/erp/juridico/domicilio")
        .acting_as(&w.admin)
        .json(json!({
            "contact_id": contact.id,
            "cnpj": "11.222.333/0001-80",
            "legal_name": "Nova Empresa S.A.",
            "legal_nature": "private",
        }))
        .await
        .assert_invalid(&["cnpj"]);
    app.post("/erp/juridico/domicilio")
        .acting_as(&w.admin)
        .json(json!({
            "contact_id": contact.id,
            "cnpj": "11.444.777/0001-61",
            "legal_name": "Nova Empresa S.A.",
            "legal_nature": "private",
        }))
        .await
        .assert_redirect();
    let client = DomicilioClient::query()
        .filter(DomicilioClient::cnpj.eq("11444777000161"))
        .first()
        .await?
        .expect("client");
    assert!(!client.monitoring_enabled, "off by default");
    Ok(client)
}

async fn complete_checklist_and_representation(app: &Application, w: &World, path: &str) {
    for (item, signed_by) in [
        ("representation", None),
        ("authorization", Some("Sócio")),
        ("dpa", None),
    ] {
        app.put(format!("{path}/checklist"))
            .acting_as(&w.admin)
            .json(json!({ "item": item, "on": "2026-11-05", "reference": "Documento 1", "signed_by": signed_by }))
            .await
            .assert_redirect();
    }
    // The authorization needs who signed it.
    app.put(format!("{path}/checklist"))
        .acting_as(&w.admin)
        .json(json!({ "item": "authorization", "on": "2026-11-05", "reference": "Documento 1" }))
        .await
        .assert_invalid(&["signed_by"]);
    app.post(format!("{path}/representantes"))
        .acting_as(&w.admin)
        .json(json!({ "user_id": w.autonomous.id, "cpf": "529.982.247-24" }))
        .await
        .assert_invalid(&["cpf"]);
    app.post(format!("{path}/representantes"))
        .acting_as(&w.admin)
        .json(json!({ "user_id": w.autonomous.id, "cpf": "529.982.247-25" }))
        .await
        .assert_redirect();
}

/// Monitoring can be switched on only once the credentials are stored and the checklist is complete.
async fn enable_monitoring_once_complete(
    app: &Application,
    w: &World,
    client_id: i64,
    path: &str,
) -> laravel::Result<()> {
    app.put(format!("{path}/credenciais"))
        .acting_as(&w.admin)
        .json(json!({ "client_id": "cliente-api", "client_secret": SECRET }))
        .await
        .assert_redirect();
    app.put(format!("{path}/monitoramento"))
        .acting_as(&w.admin)
        .json(json!({ "enabled": true }))
        .await
        .assert_redirect();
    assert!(DomicilioClient::find_or_fail(client_id).await?.monitoring_enabled);
    Ok(())
}

// --- J6: credentials ---------------------------------------------------------------------------------------------

#[laravel::test]
async fn credentials_are_never_shown_and_revoking_deletes_them(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let path = format!("/erp/juridico/domicilio/{}", w.client.id);

    app.get(&path)
        .acting_as(&w.admin)
        .await
        .assert_dont_see(SECRET)
        .assert_dont_see(CPF)
        .assert_dont_see("529.982.247-25")
        .assert_inertia()
        .equals("credential.present", true)
        .equals("representatives.0.cpf", "***.***.***-25");

    assert_secrets_encrypted_at_rest().await?;
    assert_connection_test_stores_tenant_only(&app, &w, &path).await?;

    app.delete(format!("{path}/credenciais"))
        .acting_as(&w.admin)
        .await
        .assert_redirect();
    app.assert_database_count("domicilio_credentials", 0).await;
    assert!(!DomicilioClient::find_or_fail(w.client.id).await?.monitoring_enabled);

    let logs: String = db::query!(
        "SELECT coalesce(string_agg(metadata::text, ' | '), '') FROM activity_log WHERE action LIKE 'domicilio.%'"
    )
    .scalar()
    .await?
    .unwrap_or_default();
    assert!(!logs.is_empty());
    assert!(!logs.contains(SECRET) && !logs.contains(CPF));

    Ok(())
}

/// At rest the secret and the CPF are encrypted.
async fn assert_secrets_encrypted_at_rest() -> laravel::Result<()> {
    let raw: String = db::query!("SELECT coalesce(string_agg(secret, ' | '), '') FROM domicilio_credentials")
        .scalar()
        .await?
        .unwrap_or_default();
    assert!(!raw.contains(SECRET));
    let raw: String = db::query!("SELECT coalesce(string_agg(cpf, ' | '), '') FROM domicilio_representatives")
        .scalar()
        .await?
        .unwrap_or_default();
    assert!(!raw.contains(CPF));
    Ok(())
}

/// Testing the connection stores the tenant and logs only the result.
async fn assert_connection_test_stores_tenant_only(app: &Application, w: &World, path: &str) -> laravel::Result<()> {
    app.post(format!("{path}/teste-conexao"))
        .acting_as(&w.admin)
        .await
        .assert_redirect();
    let credential = DomicilioCredential::for_client(w.client.id).await?.expect("credential");
    assert_eq!(credential.test_ok, Some(true));
    assert!(credential.tenant_id.is_some());
    assert_eq!(
        w.fake.calls(),
        vec![FakeCall::Whoami {
            on_behalf_of: CPF.to_string()
        }]
    );
    Ok(())
}

#[laravel::test]
async fn ending_the_contract_deletes_the_credentials_at_once(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.put(format!("/erp/juridico/domicilio/{}", w.client.id))
        .acting_as(&w.admin)
        .json(json!({
            "legal_name": w.client.legal_name,
            "legal_nature": "private",
            "contract_ended_on": "2027-02-01",
        }))
        .await
        .assert_redirect();
    app.assert_database_count("domicilio_credentials", 0).await;
    let client = DomicilioClient::find_or_fail(w.client.id).await?;
    assert!(!client.monitoring_enabled);
    assert!(!client.checklist_complete(), "an ended contract is never ready");

    Ok(())
}
