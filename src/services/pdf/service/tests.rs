use std::sync::{Arc, Mutex, Once};

use axum::Router;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use laravel::Application;
use laravel::config::Env;

use super::*;
use crate::services::pdf::{Document, Html, render};

const TOKEN: &str = "segredo-de-teste";

/// A status and a body, as a test writes them.
type Answer<'a> = (u16, &'a [u8]);
type Answers = Vec<(StatusCode, Vec<u8>)>;

/// Answers with each status in turn, and keeps the method, path, and authorization of every request.
#[derive(Clone)]
struct Script {
    answers: Arc<Mutex<Answers>>,
    seen: Arc<Mutex<Vec<String>>>,
}

async fn answer(State(script): State<Script>, request: Request) -> Response {
    let authorization = request.headers()[AUTHORIZATION].to_str().unwrap().to_string();
    let line = format!("{} {} {authorization}", request.method(), request.uri());
    script.seen.lock().unwrap().push(line);
    let (status, body) = script.answers.lock().unwrap().remove(0);
    (status, [("location", "/other")], body).into_response()
}

/// A local stand-in for the Worker. Returns its address and the requests it gets.
async fn worker(answers: Vec<Answer<'_>>) -> (String, Arc<Mutex<Vec<String>>>) {
    let answers = answers
        .into_iter()
        .map(|(status, body)| (StatusCode::from_u16(status).unwrap(), body.to_vec()))
        .collect();
    let script = Script {
        answers: Arc::new(Mutex::new(answers)),
        seen: Arc::default(),
    };
    let seen = Arc::clone(&script.seen);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(answer).with_state(script);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, seen)
}

/// Creating an application is what sets up TLS, and no HTTP client can be built before that, not even for plain HTTP.
fn set_up_tls() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let app = Application::configure()
            .replace_env(Env::from_iter([("APP_ENV", "testing")]))
            .try_create();
        assert!(app.is_ok());
    });
}

fn service(url: &str, token: &str) -> PdfService {
    set_up_tls();
    PdfService::new(&Pdf {
        url: Some(url.to_string()),
        token: Some(token.to_string()),
    })
}

/// The file, or the status of the error the user would see.
async fn draw(service: &PdfService) -> Result<Vec<u8>, u16> {
    let mut body = Html::new();
    body.markup("<p>").text("Teste").markup("</p>");
    let document = Document {
        title: "Teste".to_string(),
        style: "",
        body,
    };
    render(service, document).await.map_err(|error| error.status().as_u16())
}

#[tokio::test]
async fn sends_the_token_and_returns_the_file() {
    let (url, seen) = worker(vec![(200, b"%PDF-1.7 ok")]).await;
    assert_eq!(draw(&service(&url, TOKEN)).await.unwrap(), b"%PDF-1.7 ok");
    assert_eq!(*seen.lock().unwrap(), [format!("POST /render Bearer {TOKEN}")]);
}

#[tokio::test]
async fn a_busy_service_is_asked_again() {
    let (url, seen) = worker(vec![(503, b"busy"), (429, b"busy"), (200, b"%PDF-1.7 ok")]).await;
    assert!(draw(&service(&url, TOKEN)).await.is_ok());
    assert_eq!(seen.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn failures_never_become_a_file() {
    let busy: Answer = (503, b"%PDF-1.7 busy");
    let cases: Vec<(&str, Vec<Answer>)> = vec![
        ("wrong token", vec![(401, b"%PDF-1.7 no")]),
        ("engine error", vec![(500, b"%PDF-1.7 no")]),
        ("redirect", vec![(302, b"%PDF-1.7 no")]),
        ("not a PDF", vec![(200, b"<html>")]),
        ("empty", vec![(200, b"")]),
        ("busy three times", vec![busy, busy, busy]),
    ];
    for (name, answers) in cases {
        let requests = answers.len();
        let (url, seen) = worker(answers).await;
        assert_eq!(draw(&service(&url, TOKEN)).await, Err(503), "{name}");
        assert_eq!(seen.lock().unwrap().len(), requests, "{name}");
    }
}

#[tokio::test]
async fn a_huge_file_is_refused() {
    let mut huge = b"%PDF-1.7 ".to_vec();
    huge.resize(MAX_FILE + 1, b' ');
    let (url, _) = worker(vec![(200, &huge)]).await;
    assert_eq!(draw(&service(&url, TOKEN)).await, Err(503));
}

#[tokio::test]
async fn the_worker_saying_too_large_is_told_to_the_user() {
    let (url, _) = worker(vec![(413, b"{}")]).await;
    assert_eq!(draw(&service(&url, TOKEN)).await, Err(422));
}

/// The listener takes the connection and never answers.
#[tokio::test]
async fn a_silent_service_is_given_up() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut service = service(&format!("http://{}", listener.local_addr().unwrap()), TOKEN);
    service.0.as_mut().unwrap().deadline = Duration::from_millis(200);
    assert_eq!(draw(&service).await, Err(503));
}

#[tokio::test]
async fn an_unreachable_service_is_a_503() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    assert_eq!(draw(&service(&url, TOKEN)).await, Err(503));
}

/// Client documents may only travel encrypted, and only when both settings are there.
#[test]
fn only_a_complete_and_safe_configuration_is_used() {
    for (url, token, used) in [
        ("https://pdf.example.com", TOKEN, true),
        ("https://pdf.example.com/", TOKEN, true),
        ("http://127.0.0.1:8790", TOKEN, true),
        ("http://localhost:8790", TOKEN, true),
        ("http://[::1]:8790", TOKEN, true),
        ("https://user@pdf.example.com", TOKEN, false),
        ("https://user:pass@pdf.example.com", TOKEN, false),
        ("https://pdf.example.com/v1", TOKEN, false),
        ("https://pdf.example.com/?env=prod", TOKEN, false),
        ("https://pdf.example.com/#a", TOKEN, false),
        ("http://pdf.example.com", TOKEN, false),
        ("http://127.0.0.1.example.com", TOKEN, false),
        ("ftp://127.0.0.1", TOKEN, false),
        ("pdf.example.com", TOKEN, false),
        ("https://pdf.example.com", " ", false),
        ("", TOKEN, false),
        ("https://pdf.example.com", "a\nb", false),
    ] {
        assert_eq!(service(url, token).0.is_ok(), used, "{url:?} {token:?}");
    }
}
