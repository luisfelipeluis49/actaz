use std::sync::Arc;

use laravel::container::Registrar;
use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::PreventRequestForgery;
use laravel::http::{MiddlewareConfig, MiddlewareGroup, layer};
use laravel::{Application, inertia, model};
use tower_http::compression::CompressionLayer;

use crate::config::deployment::Deployment;
use crate::config::services::Pdf;
use crate::http::middleware::resolve_firm::redirect_marketing_www;
use crate::http::middleware::{
    HandleInertiaRequests, cache_build_assets, deliver_last_word, ensure_active_membership,
    refuse_remember_me_under_limits, refuse_unknown_hosts,
};
use crate::models::User;
use crate::routes;
use crate::services::agent_runtime::RuntimeLlmOverride;
use crate::services::agents::gemini::{GeminiTransport, NoNetworkGeminiTransport, ReqwestGeminiTransport};
use crate::services::connectors::{ConnectorTransport, NoNetworkConnectorTransport, ReqwestConnectorTransport};
use crate::services::court_filing::{
    AutomatedFilerSource, ChannelCapabilitySource, LiveFilerSource, RuntimeChannelCapabilities,
};
use crate::services::pdf::{PdfRenderer, PdfService};
use crate::services::public_api::PublicApiRateLimitOverride;
use crate::services::webhooks_outbound::{
    NoNetworkWebhookTransport, ReqwestWebhookTransport, WebhookTransport, WebhookTransportOverride,
};
use crate::services::whatsapp::{
    NoNetworkWhatsappTransport, ReqwestWhatsappTransport, WhatsappClientOverride, WhatsappTransport,
    WhatsappTransportOverride,
};

laravel::db::migrations!(fn migrations = "database/migrations");

/// Form fields never flashed back as old input: sealed-case text and court credentials never reach the session
/// (#28, ADR 0014). Inertia forms keep their own state, so no page reads these back.
const DONT_FLASH: [&str; 40] = [
    "portal_login",
    "portal_password",
    "portal_notes",
    "account_number",
    "pix_key",
    // Domicílio API credentials and representatives' CPFs (#82)
    "client_id",
    "client_secret",
    "cpf",
    "title",
    "case_number",
    "subject",
    "opposing_party",
    "description",
    // Public CRM intake free text can include sensitive information (#112).
    "message",
    "summary",
    "party_name",
    "document",
    "tax_document",
    "contact_person",
    "address_postal_code",
    "address_street",
    "address_number",
    "address_complement",
    "address_district",
    "address_city_ibge",
    "justification",
    "waiver_reason",
    // Proposal and fee-table forms carry confidential pricing and terms.
    "terms",
    "pricing",
    "minimum_cents",
    // Payment provider credentials and payer documents.
    "api_key",
    "webhook_token",
    // Client portal login tokens and OTP codes.
    "code",
    "token",
    // 2FA & password fields (#74).
    "recovery_code",
    "current_password",
    "new_password",
    // Court filing certificate custody credentials (#359, ADR 0079).
    "pin",
    "credential_ref",
    "pfx",
];

/// Endpoints that receive uploads or third-party callbacks and cannot carry a CSRF token.
const CSRF_EXEMPT: [&str; 9] = [
    "/erp/juridico/documentos",
    "/erp/juridico/prazos/*/protocolo",
    "/adm/site-identity/*/theme/logo",
    "/adm/site-identity/*/theme/favicon",
    "/adm/lgpd/governanca/ripd",
    "/portal/solicitacoes/*/upload",
    "/webhooks/whatsapp",
    "/webhooks/assinaturas/zapsign",
    "/mcp",
];

fn register_services(services: &mut Registrar) {
    let testing = services.config().app.env == laravel::config::app::Environment::Testing;
    let transport: Arc<dyn GeminiTransport> = if testing {
        Arc::new(NoNetworkGeminiTransport)
    } else {
        Arc::new(ReqwestGeminiTransport)
    };
    services.instance_as(transport);
    let connector_transport: Arc<dyn ConnectorTransport> = if testing {
        Arc::new(NoNetworkConnectorTransport)
    } else {
        Arc::new(ReqwestConnectorTransport)
    };
    services.instance_as(connector_transport);
    services.instance(RuntimeLlmOverride(None));
    let whatsapp_transport: Arc<dyn WhatsappTransport> = if testing {
        Arc::new(NoNetworkWhatsappTransport)
    } else {
        Arc::new(ReqwestWhatsappTransport::new().expect("failed to build WhatsApp HTTP client"))
    };
    services.instance_as(whatsapp_transport);
    services.instance(WhatsappClientOverride(None));
    services.instance(WhatsappTransportOverride(None));
    services.instance(crate::services::signing::SignerOverride::default());
    services.instance(crate::services::process_monitoring::ProcessSourceOverride::default());
    let webhook_transport: Arc<dyn WebhookTransport> = if testing {
        Arc::new(NoNetworkWebhookTransport)
    } else {
        Arc::new(ReqwestWebhookTransport)
    };
    services.instance_as(webhook_transport);
    services.instance(WebhookTransportOverride::default());
    services.instance(PublicApiRateLimitOverride::default());
    services.instance(crate::services::nfse::TaxStartOverride::default());
    services.instance(crate::services::firm_hosts::FirmHosts::default());
    services.instance_as(Arc::new(RuntimeChannelCapabilities) as Arc<dyn ChannelCapabilitySource>);
    services.instance_as(Arc::new(LiveFilerSource) as Arc<dyn AutomatedFilerSource>);
    register_pdf_renderer(services, testing);
}

fn register_pdf_renderer(services: &mut Registrar, testing: bool) {
    let service = if testing {
        PdfService::disabled()
    } else {
        PdfService::new(services.config().section::<Pdf>())
    };
    services.instance_as(Arc::new(service) as Arc<dyn PdfRenderer>);
}

/// `HandleInertiaRequests` loads the user, which signs in with a remember cookie, so the refusal of that cookie is first.
fn web_middleware(web: &mut MiddlewareGroup) {
    web.append(refuse_remember_me_under_limits)
        .append(inertia::middleware(HandleInertiaRequests))
        .append(ensure_active_membership);
}

pub fn configure() -> ApplicationBuilder {
    // Runs once after every provider boots, before the first request; an error stops the app (ADR 0076).
    without_start_checks().booted(async |_| start_checks().await)
}

/// The application without the checks of its start, for a test of a production application that has no database.
pub fn without_start_checks() -> ApplicationBuilder {
    Application::configure()
        // laravel-rust searches only this crate by itself (ADR 0089).
        .with_providers(|providers| {
            providers.add(actaz_core::CoreServiceProvider);
        })
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .routes(routes::mcp::routes)
                .routes(routes::site_files::routes)
                .routes(routes::webhooks::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        .with_errors(|errors, _| {
            // Sealed-case text and court credentials never reach the session as old input (#28, ADR 0014).
            // Inertia forms keep their own state, so no page reads these back...
            errors.dont_flash(DONT_FLASH);
        })
        .with_middleware(|middleware, config| {
            trust_senders(middleware, config.section::<Deployment>());
            middleware
                .append(refuse_unknown_hosts)
                .append(redirect_marketing_www)
                .append(cache_build_assets)
                .append(layer(CompressionLayer::new()))
                .append(deliver_last_word);
            middleware.replace(PreventRequestForgery::new().except(CSRF_EXEMPT));
            middleware.web(web_middleware);
        })
        .with_services(register_services)
}

/// Which proxies and hosts count (ADR 0090).
fn trust_senders(middleware: &mut MiddlewareConfig, deployment: &Deployment) {
    // An empty list trusts nobody. Without this call, the framework decides by the hosting platform.
    middleware.trust_proxies(deployment.trusted_proxies());
    // `refuse_unknown_hosts` checks the hosts instead: the domains of the firms are in the database.
    middleware.trust_hosts(["*"]);
}

/// The logger is installed before the boot hook, so a warning from here is seen (#450).
async fn start_checks() -> laravel::Result<()> {
    crate::services::production_settings_check::boot_check()?;
    crate::services::session_driver_check::boot_check()?;
    crate::services::db_role_check::boot_check().await?;
    crate::services::demo_account_check::boot_check().await
}

pub fn create() -> Application {
    configure().create()
}
