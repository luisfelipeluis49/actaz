//! Walks through every address that a visitor without an account can open, on the host of each firm. The addresses come
//! from the router, so a new public page is walked through without a change here.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use app::models::PublicSiteContent;
use app::services::site_assistant::system_prompt;
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::{DEMO_HOST, DEMO_WORDS, HOST, OWN_WORDS, bare_firm, found, get, published_firm};

/// Middleware that lets no visitor in without an account.
const PRIVATE: [&str; 3] = ["Authenticate", "require_public_api_token", "require_portal_session"];
/// The props that the pages of the website get besides the shared ones.
const PAGE_PROPS: [&str; 11] = [
    "site",
    "seo",
    "publicIdentity",
    "siteTheme",
    "slug",
    "title",
    "summary",
    "controller",
    "dpo",
    "assistantEnabled",
    "assistantTransfer",
];

/// The values for the parameter of an address. A new public address with another parameter needs its values here.
fn samples(uri: &str) -> Vec<String> {
    let values: &[&str] = match uri.split_once('{').map(|(before, _)| before) {
        None => return vec![uri.to_owned()],
        Some("/atuacao/") => &["direito-imobiliario", "direito-do-consumidor", "direito-tributario"],
        // `/{fallback}` and `/api/{fallback}` answer an unknown address.
        Some("/convites/" | "/blog/" | "/api/" | "/") => &["inexistente"],
        Some(other) => panic!("{other} has a parameter: add its values to samples()"),
    };
    let (before, _) = uri.split_once('{').expect("a parameter");
    values.iter().map(|value| format!("{before}{value}")).collect()
}

fn public_paths(app: &Application) -> Vec<String> {
    let routes = app.routes();
    let mut paths = BTreeSet::new();
    for route in routes.iter() {
        let is_private = route
            .middleware
            .iter()
            .any(|name| PRIVATE.contains(&name.rsplit("::").next().unwrap_or(name)));
        if !is_private && route.methods.iter().any(|method| method == "GET") {
            paths.extend(samples(&route.uri));
        }
    }
    paths.into_iter().collect()
}

/// Everything that a host answers: the status and the body of every public address, headers included. An answer may
/// repeat the address that the visitor typed, so that is taken out of it.
async fn walk(app: &Application, host: &str) -> BTreeMap<String, (u16, String)> {
    let mut answers = BTreeMap::new();
    for path in public_paths(app) {
        let response = get(app, host, &path).await;
        let mut answer = format!("{:?}\n{}", response.headers(), response.text());
        if path != "/" {
            answer = answer.replace(&path, "").replace(&path.replace('/', r"\/"), "");
        }
        answers.insert(path, (response.status().as_u16(), answer));
    }
    answers
}

fn assert_no_words(answers: &BTreeMap<String, (u16, String)>, words: &[&str]) {
    for (path, (_, body)) in answers {
        assert_eq!(
            found(words, body),
            Vec::<&str>::new(),
            "{path} shows data of the other firm"
        );
    }
}

fn assert_all_words(answers: &BTreeMap<String, (u16, String)>, words: &[&str]) {
    let all: String = answers.values().map(|(_, body)| body.as_str()).collect();
    assert_eq!(found(words, &all), words, "the walk must be able to see these words");
}

#[laravel::test]
async fn no_public_address_shows_data_of_another_firm(app: Application) -> laravel::Result<()> {
    published_firm().await?;
    let (demo, own) = (walk(&app, DEMO_HOST).await, walk(&app, HOST).await);
    // The controls: the same search finds every word on the host of its own firm.
    assert_all_words(&demo, &DEMO_WORDS);
    assert_all_words(&own, &OWN_WORDS);
    assert_no_words(&demo, &OWN_WORDS);
    assert_no_words(&own, &DEMO_WORDS);

    for path in [
        "/",
        "/escritorio",
        "/atuacao",
        "/atuacao/direito-imobiliario",
        "/contato",
        "/privacidade",
    ] {
        assert_eq!((demo[path].0, own[path].0), (200, 200), "{path}");
    }
    assert_eq!(
        own["/atuacao/direito-tributario"].0, 404,
        "the firm has not published this area"
    );
    Ok(())
}

#[laravel::test]
async fn a_firm_without_content_has_a_website_without_empty_or_foreign_pages(app: Application) -> laravel::Result<()> {
    bare_firm().await?;
    let answers = walk(&app, HOST).await;
    assert_no_words(&answers, &DEMO_WORDS);
    let status = |path: &str| answers[path].0;
    for path in [
        "/",
        "/agendamento",
        "/clientes",
        "/contato",
        "/privacidade",
        "/site-assets/icone.svg",
    ] {
        assert_eq!(status(path), 200, "{path}");
    }
    let empty = [
        "/escritorio",
        "/atuacao",
        "/atuacao/direito-imobiliario",
        "/site-assets/logo",
    ];
    for path in empty {
        assert_eq!(status(path), 404, "{path}");
        assert!(!answers["/sitemap.xml"].1.contains(&format!("{path}<")), "{path}");
    }
    Ok(())
}

/// The address of a small firm may be a home. It is public only after an administrator has saved it for the website.
#[laravel::test]
async fn the_record_of_a_firm_is_not_public(app: Application) -> laravel::Result<()> {
    let words = ["ipiranga", "3456-7890", "1134567890"];
    let mut firm = published_firm().await?;
    let saved_blank = PublicSiteContent::default();
    for content in [None, Some(saved_blank)] {
        update!(firm {
            phone: Some("(11) 3456-7890".to_owned()),
            address: Some("Rua Ipiranga, 77, São Paulo/SP".to_owned()),
            public_site_content: content,
        })
        .await?;
        let mut answers = walk(&app, HOST).await;
        assert_no_words(&answers, &["ipiranga"]);
        // The sign-in of the client portal gives the clients this phone for help.
        answers.retain(|path, _| !path.starts_with("/portal/"));
        assert_no_words(&answers, &words);
        assert_eq!(found(&words, &system_prompt(&firm)), Vec::<&str>::new());
    }
    Ok(())
}

/// The addresses of the sitemap are exactly the pages that exist.
#[laravel::test]
async fn the_sitemap_lists_the_pages_of_its_firm(app: Application) -> laravel::Result<()> {
    published_firm().await?;
    let sitemap = get(&app, HOST, "/sitemap.xml").await.text().to_string();
    let listed: BTreeSet<_> = sitemap
        .split("<loc>https://mouratavares.example.test")
        .skip(1)
        .filter_map(|part| part.split_once('<').map(|(path, _)| path.to_owned()))
        .collect();
    let existing: BTreeSet<_> = pages(&app, HOST).await.into_iter().map(|(path, _)| path).collect();
    assert_eq!(listed, existing);
    Ok(())
}

#[laravel::test]
async fn the_icon_of_a_firm_without_one_has_its_initials_and_colour(app: Application) -> laravel::Result<()> {
    published_firm().await?;
    let icon = get(&app, HOST, "/site-assets/icone.svg").await;
    icon.assert_ok()
        .assert_header("content-type", "image/svg+xml")
        .assert_header("vary", "Host")
        .assert_header("x-content-type-options", "nosniff")
        .assert_header_missing("set-cookie");
    let svg = icon.text().to_string();
    assert!(svg.contains(">MT</text>") && svg.contains("#1e2e45"), "{svg}");
    Ok(())
}

/// The pages of the website on a host: address, component and props.
async fn pages(app: &Application, host: &str) -> Vec<(String, Value)> {
    let mut pages = Vec::new();
    for (path, (status, body)) in walk(app, host).await {
        if status != 200 || !body.contains("Site/") && !body.contains(r"Site\/") {
            continue;
        }
        let response = get(app, host, &path).await;
        let inertia = response.assert_inertia();
        let page = inertia.page();
        let props: BTreeMap<_, _> = PAGE_PROPS
            .iter()
            .filter_map(|name| inertia.prop(name).map(|value| (*name, value.clone())))
            .collect();
        pages.push((
            path.clone(),
            json!({ "path": path, "component": page.component, "props": props }),
        ));
    }
    pages
}

/// The pages get their texts in the browser code, which this program does not run. It keeps the props of every page of
/// both firms in a file, and `tests/own-website.test.mjs` draws them and searches the result. After a change of the
/// props, run this test with `WRITE_FIXTURES=1`.
#[laravel::test]
async fn the_drawn_pages_have_the_props_of_the_server(app: Application) -> laravel::Result<()> {
    let mut own = published_firm().await?;
    let mut fixture = serde_json::Map::new();
    for (name, host) in [("demo", DEMO_HOST), ("own", HOST)] {
        fixture.insert(name.to_owned(), pages_json(&app, host).await);
    }
    update!(own { domain: None }).await?;
    bare_firm().await?;
    fixture.insert("bare".to_owned(), pages_json(&app, HOST).await);

    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/own-website/pages.json");
    let text = serde_json::to_string_pretty(&fixture)? + "\n";
    if std::env::var_os("WRITE_FIXTURES").is_some() {
        std::fs::write(&file, &text)?;
    }
    let committed: Value = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
    assert_eq!(committed, Value::Object(fixture), "run this test with WRITE_FIXTURES=1");
    Ok(())
}

async fn pages_json(app: &Application, host: &str) -> Value {
    pages(app, host).await.into_iter().map(|(_, page)| page).collect()
}
