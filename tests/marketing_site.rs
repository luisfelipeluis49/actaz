use app::models::MarketingInquiry;
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const MARKETING_HOST: &str = "actaz.com.br";
const MARKETING_ORIGIN: &str = "https://actaz.com.br";
const PREVIOUS_KEY: &str = "test-only-old-key-for-mkt-rotate";

fn marketing_app() -> Application {
    app::testing::configure()
        .with_env("ACTAZ_MARKETING_HOST", MARKETING_HOST)
        .create()
}

fn marketing_app_indexed() -> Application {
    app::testing::configure()
        .with_env("ACTAZ_MARKETING_HOST", MARKETING_HOST)
        .with_env("ACTAZ_MARKETING_ALLOW_INDEXING", "true")
        .create()
}

fn marketing_app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("ACTAZ_MARKETING_HOST", MARKETING_HOST)
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .create()
}

fn valid_payload() -> Value {
    json!({
        "name": "Marina Costa",
        "email": "marina@costaadv.com.br",
        "firm": "Costa & Associados",
        "phone": "(11) 98765-4321",
        "team_size": "6-20",
        "message": "Queremos conhecer o controle de prazos e o GED do ActaZ.",
        "lgpd_consent": true,
        "consent_text_version": "marketing-demo-2026-12",
        "website": "",
    })
}

/// (path, component, page type, OG file, breadcrumb length)
const PAGE_CASES: [(&str, &str, &str, &str, usize); 8] = [
    ("/", "Marketing/Home", "home", "og-home.jpg", 1),
    ("/produtos", "Marketing/Produtos", "produtos", "og-produtos.jpg", 2),
    ("/solucoes", "Marketing/Solucoes", "solucoes", "og-solucoes.jpg", 2),
    ("/clientes", "Marketing/Clientes", "clientes", "og-clientes.jpg", 2),
    ("/seguranca", "Marketing/Seguranca", "seguranca", "og-seguranca.jpg", 2),
    ("/blog", "Marketing/Blog", "blog", "og-blog.jpg", 2),
    ("/empresa", "Marketing/Empresa", "empresa", "og-empresa.jpg", 2),
    ("/contato", "Marketing/Contato", "contato", "og-contato.jpg", 2),
];

#[laravel::test(app = marketing_app)]
async fn marketing_host_renders_all_pages_with_exact_seo_props(app: Application) {
    for (path, component, page_type, og_file, crumb_len) in PAGE_CASES {
        let response = app.get(path).header("host", MARKETING_HOST).await;
        response.assert_ok().assert_header("x-robots-tag", "noindex, nofollow");

        let og_path = std::path::Path::new("public/images/marketing").join(og_file);
        let og_bytes = std::fs::metadata(&og_path)
            .unwrap_or_else(|_| panic!("{og_path:?} exists"))
            .len();
        assert!(og_bytes < 300_000, "{og_file} is {og_bytes} bytes");

        let expected_canonical = format!("{MARKETING_ORIGIN}{path}");
        let expected_og = format!("{MARKETING_ORIGIN}/images/marketing/{og_file}");
        let inertia = response.assert_inertia();
        inertia
            .component(component)
            .equals("origin", MARKETING_ORIGIN)
            .equals("seo.pageType", page_type)
            .equals("seo.canonicalUrl", expected_canonical.as_str())
            .equals("seo.ogImageUrl", expected_og.as_str())
            .equals("seo.breadcrumbs.0.name", "Início")
            .equals("seo.breadcrumbs.0.url", format!("{MARKETING_ORIGIN}/").as_str());
        assert_eq!(
            inertia.prop("seo.breadcrumbs").unwrap().as_array().unwrap().len(),
            crumb_len
        );
        if path == "/contato" {
            inertia.equals("contactFlash", Value::Null);
        }
    }
}

#[laravel::test(app = marketing_app)]
async fn blog_post_renders_by_slug_and_unknown_slug_is_not_found(app: Application) {
    let slug = "prazos-processuais-nao-devem-ser-calculados-por-ia";
    let response = app.get(&format!("/blog/{slug}")).header("host", MARKETING_HOST).await;
    response.assert_ok();
    let inertia = response.assert_inertia();
    inertia
        .component("Marketing/BlogPost")
        .equals("slug", slug)
        .equals("seo.pageType", "artigo")
        .equals("seo.canonicalUrl", format!("{MARKETING_ORIGIN}/blog/{slug}").as_str())
        .equals("seo.breadcrumbs.1.name", "Blog");
    assert_eq!(inertia.prop("seo.breadcrumbs").unwrap().as_array().unwrap().len(), 3);

    app.get("/blog/nao-existe")
        .header("host", MARKETING_HOST)
        .await
        .assert_not_found();
    let sitemap = app.get("/sitemap.xml").header("host", MARKETING_HOST).await;
    assert!(sitemap.text().contains(&format!("/blog/{slug}")));
}

#[laravel::test(app = marketing_app)]
async fn recursos_redirects_permanently_to_blog_on_the_marketing_host(app: Application) {
    let response = app.get("/recursos").header("host", MARKETING_HOST).await;
    response.assert_status(301);
    response.assert_header("location", "/blog");
}

#[laravel::test(app = marketing_app)]
async fn planos_redirects_permanently_to_solucoes_on_the_marketing_host(app: Application) {
    let response = app.get("/planos").header("host", MARKETING_HOST).await;
    response.assert_status(301);
    response.assert_header("location", "/solucoes");
}

#[laravel::test(app = marketing_app)]
async fn clientes_renders_marketing_page_on_marketing_host_and_site_page_on_tenant_host(app: Application) {
    app.get("/clientes")
        .header("host", MARKETING_HOST)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Marketing/Clientes");
    app.get("/clientes")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Site/Clients");
}

#[laravel::test(app = marketing_app)]
async fn marketing_host_serves_sitemap_and_noindex_robots_by_default(app: Application) {
    let sitemap = app.get("/sitemap.xml").header("host", MARKETING_HOST).await;
    sitemap
        .assert_ok()
        .assert_header_contains("content-type", "application/xml");
    let xml = sitemap.text();
    for (path, ..) in PAGE_CASES {
        assert!(xml.contains(&format!("<loc>{MARKETING_ORIGIN}{path}</loc>")), "{path}");
    }
    assert!(
        !xml.contains("/planos"),
        "the redirected /planos stays out of the sitemap"
    );

    let robots = app.get("/robots.txt").header("host", MARKETING_HOST).await;
    robots.assert_ok().assert_header_contains("content-type", "text/plain");
    let text = robots.text();
    assert_eq!(text, "User-agent: *\nDisallow: /\n");
}

#[laravel::test(app = marketing_app_indexed)]
async fn marketing_host_allows_indexing_when_enabled(app: Application) {
    let home = app.get("/").header("host", MARKETING_HOST).await;
    home.assert_ok().assert_header_missing("x-robots-tag");

    let robots = app.get("/robots.txt").header("host", MARKETING_HOST).await;
    robots.assert_ok().assert_header_contains("content-type", "text/plain");
    let text = robots.text();
    assert!(text.contains("Allow: /"));
    assert!(text.contains(&format!("Sitemap: {MARKETING_ORIGIN}/sitemap.xml")));
}

#[laravel::test(app = marketing_app)]
async fn strict_host_isolation_between_marketing_and_tenant_hosts(app: Application) {
    for path in [
        "/atuacao/civil",
        "/atuacao/direito-tributario",
        "/privacidade",
        "/escritorio",
    ] {
        app.get(path).header("host", MARKETING_HOST).await.assert_not_found();
    }
    app.post("/contato")
        .header("host", MARKETING_HOST)
        .json(json!({}))
        .await
        .assert_not_found();

    // Default/tenant host still serves Site/* and rejects marketing-only routes.
    app.get("/").await.assert_ok().assert_inertia().component("Site/Home");
    app.get("/contato")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Site/Contact");
    for path in [
        "/seguranca",
        "/planos",
        "/produtos",
        "/solucoes",
        "/recursos",
        "/blog",
        "/blog/prazos-processuais-nao-devem-ser-calculados-por-ia",
        "/empresa",
    ] {
        app.get(path).await.assert_not_found();
    }
    app.post("/contato-comercial")
        .json(valid_payload())
        .await
        .assert_not_found();
}

async fn assert_inquiry_stored_encrypted() -> laravel::Result<()> {
    let raw = db::query!(
        "SELECT name_encrypted, email_encrypted, phone_encrypted, message_encrypted
         FROM marketing_inquiries LIMIT 1"
    )
    .select_one()
    .await?
    .unwrap();
    for (col, secret) in [
        ("name_encrypted", "Marina Costa"),
        ("email_encrypted", "marina@costaadv.com.br"),
        ("phone_encrypted", "98765-4321"),
        ("message_encrypted", "controle de prazos"),
    ] {
        let ciphertext: String = raw.try_get(col)?;
        assert!(!ciphertext.contains(secret), "{col} leaked plaintext");
    }

    let inquiry = MarketingInquiry::query().first_or_fail().await?;
    assert_eq!(inquiry.name_encrypted.as_str(), "Marina Costa");
    assert_eq!(inquiry.email_encrypted.as_str(), "marina@costaadv.com.br");
    assert_eq!(
        inquiry.phone_encrypted.as_deref().map(String::as_str),
        Some("(11) 98765-4321")
    );
    assert_eq!(inquiry.firm_name.as_deref(), Some("Costa & Associados"));
    assert_eq!(inquiry.team_size.as_deref(), Some("6-20"));
    assert_eq!(inquiry.consent_text_version, "marketing-demo-2026-12");
    Ok(())
}

#[laravel::test(app = marketing_app)]
async fn commercial_contact_encrypts_pii_and_flashes_once(app: Application) -> laravel::Result<()> {
    let post_res = app
        .post("/contato-comercial")
        .header("host", MARKETING_HOST)
        .json(valid_payload())
        .await;
    post_res.assert_redirect().assert_header("location", "/contato");

    app.assert_database_count("marketing_inquiries", 1).await;
    assert_inquiry_stored_encrypted().await?;

    let after = app
        .get("/contato")
        .header("host", MARKETING_HOST)
        .with_cookies_from(&post_res)
        .await;
    after
        .assert_ok()
        .assert_inertia()
        .component("Marketing/Contato")
        .equals("contactFlash.status", "sent");

    let second = app
        .get("/contato")
        .header("host", MARKETING_HOST)
        .with_cookies_from(&after)
        .await;
    second.assert_ok().assert_inertia().equals("contactFlash", Value::Null);
    Ok(())
}

#[laravel::test(app = marketing_app)]
async fn commercial_contact_rejects_invalid_submissions_with_422(app: Application) {
    let cases = [
        (
            json!({
                "name": "", "email": "not-an-email", "message": "curta",
                "lgpd_consent": false, "consent_text_version": "marketing-demo-2026-12",
            }),
            vec!["name", "email", "message", "lgpd_consent"],
        ),
        (
            json!({
                "name": "Marina Costa", "email": "marina@costaadv.com.br",
                "team_size": "999",
                "message": "Mensagem suficientemente longa para validar.",
                "lgpd_consent": true, "consent_text_version": "outdated-v1",
            }),
            vec!["team_size", "consent_text_version"],
        ),
    ];

    for (payload, expected_fields) in cases {
        let response = app
            .post("/contato-comercial")
            .header("host", MARKETING_HOST)
            .header("accept", "application/json")
            .json(payload)
            .await;
        response.assert_status(422);
        let body: Value = response.json();
        let errors = body["errors"].as_object().expect("validation errors object");
        for field in expected_fields {
            assert!(errors.contains_key(field), "missing validation error for {field}");
        }
    }
    app.assert_database_count("marketing_inquiries", 0).await;
}

#[laravel::test(app = marketing_app)]
async fn commercial_contact_honeypot_silently_redirects_without_persisting(app: Application) {
    let mut payload = valid_payload();
    payload["website"] = json!("https://spam.example.invalid");

    let post_res = app
        .post("/contato-comercial")
        .header("host", MARKETING_HOST)
        .json(payload)
        .await;
    post_res.assert_redirect().assert_header("location", "/contato");

    app.assert_database_count("marketing_inquiries", 0).await;

    app.get("/contato")
        .header("host", MARKETING_HOST)
        .with_cookies_from(&post_res)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("contactFlash.status", "sent");
}

async fn seed_previous_key_inquiry() -> laravel::Result<i64> {
    let previous = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?;
    let name = previous.encrypt_string("Carlos Mendes")?;
    let email = previous.encrypt_string("carlos@mendes.adv.br")?;
    let phone = previous.encrypt_string("11911112222")?;
    let message = previous.encrypt_string("Interesse no plano para 10 advogados.")?;
    let id = db::query!(
        "INSERT INTO marketing_inquiries
         (name_encrypted, email_encrypted, phone_encrypted, message_encrypted, firm_name, team_size, consent_text_version, consented_at, created_at)
         VALUES ({name}, {email}, {phone}, {message}, 'Mendes Adv', '6-20', 'marketing-demo-2026-12', now(), now())
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    Ok(id)
}

#[laravel::test(app = marketing_app_with_previous_key)]
async fn sealed_rotate_keys_reencrypts_marketing_inquiries(app: Application) -> laravel::Result<()> {
    let id = seed_previous_key_inquiry().await?;
    let before = MarketingInquiry::query()
        .filter(MarketingInquiry::id.eq(id))
        .first_or_fail()
        .await?;
    assert!(before.name_encrypted.uses_previous_key());

    app.command("sealed:rotate-keys").await.assert_successful();

    let after = MarketingInquiry::query()
        .filter(MarketingInquiry::id.eq(id))
        .first_or_fail()
        .await?;
    assert!(!after.name_encrypted.uses_previous_key());
    assert!(!after.email_encrypted.uses_previous_key());
    assert!(!after.phone_encrypted.as_ref().unwrap().uses_previous_key());
    assert!(!after.message_encrypted.uses_previous_key());
    assert_eq!(after.name_encrypted.as_str(), "Carlos Mendes");
    assert_eq!(after.email_encrypted.as_str(), "carlos@mendes.adv.br");
    assert_eq!(
        after.phone_encrypted.as_deref().map(String::as_str),
        Some("11911112222")
    );
    assert_eq!(
        after.message_encrypted.as_str(),
        "Interesse no plano para 10 advogados."
    );
    Ok(())
}

fn marketing_app_verified() -> Application {
    app::testing::configure()
        .with_env("ACTAZ_MARKETING_HOST", MARKETING_HOST)
        .with_env("ACTAZ_GOOGLE_SITE_VERIFICATION", "token-abc_123")
        .create()
}

#[laravel::test(app = marketing_app)]
async fn www_host_redirects_permanently_to_the_canonical_origin_keeping_path_and_query(app: Application) {
    let response = app
        .get("/produtos?utm_source=x&a=b")
        .header("host", "www.actaz.com.br")
        .await;
    response.assert_status(301);
    response.assert_header("location", "https://actaz.com.br/produtos?utm_source=x&a=b");

    let root = app.get("/").header("host", "WWW.actaz.com.br:443").await;
    root.assert_status(301);
    root.assert_header("location", "https://actaz.com.br/");

    app.get("/produtos").header("host", MARKETING_HOST).await.assert_ok();
}

#[laravel::test(app = marketing_app)]
async fn llms_txt_lists_every_page_on_the_marketing_host_only(app: Application) {
    let response = app.get("/llms.txt").header("host", MARKETING_HOST).await;
    response
        .assert_ok()
        .assert_header_contains("content-type", "text/plain")
        .assert_header_contains("content-type", "utf-8")
        .assert_header("x-robots-tag", "noindex, nofollow");
    let text = response.text();
    assert!(text.starts_with("# ActaZ\n\n> "), "{text}");
    assert!(text.contains("\n## Páginas\n"));
    for (path, ..) in PAGE_CASES {
        assert!(text.contains(&format!("]({MARKETING_ORIGIN}{path}): ")), "{path}");
    }
    app.get("/llms.txt")
        .header("host", "tenant.example.com")
        .await
        .assert_not_found();
}

#[laravel::test(app = marketing_app_indexed)]
async fn llms_txt_is_indexable_when_indexing_is_enabled(app: Application) {
    let response = app.get("/llms.txt").header("host", MARKETING_HOST).await;
    response.assert_ok().assert_header_missing("x-robots-tag");
}

#[laravel::test(app = marketing_app_verified)]
async fn search_console_token_is_exposed_only_when_configured(app: Application) {
    let response = app.get("/").header("host", MARKETING_HOST).await;
    response
        .assert_inertia()
        .equals("seo.googleSiteVerification", "token-abc_123");
}

#[laravel::test(app = marketing_app)]
async fn search_console_token_is_absent_by_default(app: Application) {
    let response = app.get("/").header("host", MARKETING_HOST).await;
    assert!(response.assert_inertia().prop("seo.googleSiteVerification").is_none());
}
