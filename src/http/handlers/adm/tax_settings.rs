//! "Configurações fiscais" (#519, ADR 0072): the one page with every setting that changes a tax. Each part has its own
//! right, and each form keeps its own endpoint, which checks that right again.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, Firm, FirmPolicy, TaxPolicy, User};
use crate::services::{invoicing, nfse, taxes};

pub const PATH: &str = "/erp/adm/impostos/config";

/// Who may change what. Nobody without one of the three opens the page.
struct Rights {
    /// Rates and due days of the estimate.
    profile: bool,
    /// Regime, recognition of revenue, and ISS (its rate and who withholds it belong to administrators).
    finance: bool,
    /// NFS-e and its certificate.
    admin: bool,
}

impl Rights {
    async fn of(user: &User, firm: &Firm) -> Self {
        Self {
            profile: TaxPolicy::manage(user, firm.id).await,
            finance: FinancePolicy::manage(user, firm.id).await,
            admin: FirmPolicy::manage_site_identity(user, firm).await,
        }
    }

    const fn any(&self) -> bool {
        self.profile || self.finance || self.admin
    }
}

/// Whether a link to the page leads this person anywhere.
pub async fn may_open(user: &User, firm: &Firm) -> bool {
    Rights::of(user, firm).await.any()
}

#[derive(Serialize)]
struct IssProps {
    settings: invoicing::IssSettings,
    /// Old rates among which the firm still has to choose.
    rate_options: Vec<i32>,
}

#[derive(Serialize)]
struct NfseProps {
    settings: nfse::FirmNfseSettings,
    route: nfse::ProviderRoute,
    cert_custody_enabled: bool,
    certificates: Vec<nfse::FirmCertificateSummary>,
    rules_start: &'static str,
    /// Why no real note can be issued yet, from the server's own switch.
    production_notice: Option<&'static str>,
}

async fn iss_props(firm_id: i64) -> laravel::Result<IssProps> {
    let settings = invoicing::iss_settings(firm_id).await?;
    let rate_options = if settings.iss_fixo {
        Vec::new()
    } else {
        invoicing::iss_rate_options(firm_id).await?
    };
    Ok(IssProps { settings, rate_options })
}

async fn nfse_props(firm: &Firm, legal_form: &str) -> laravel::Result<NfseProps> {
    let settings = nfse::get_settings(firm.id).await?;
    let route = settings.resolve_route(legal_form, nfse::SAO_PAULO_PROVIDER_AVAILABLE);
    Ok(NfseProps {
        settings,
        route,
        cert_custody_enabled: firm.nfse_cert_custody_enabled,
        certificates: nfse::list_firm_certificates(firm.id).await?,
        rules_start: nfse::tax_start().await?.date(),
        production_notice: (!nfse::production_released(firm.id)).then_some(nfse::PRODUCTION_NOT_RELEASED_MESSAGE),
    })
}

pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let rights = Rights::of(&user, &ctx.firm).await;
    if !rights.any() {
        return Err(laravel::abort(403));
    }
    let fiscal = taxes::firm_fiscal(ctx.firm.id).await?;
    let profile = match rights.profile && fiscal.regime.is_some() {
        true => Some(taxes::profile(ctx.firm.id).await?),
        false => None,
    };
    let iss = match rights.finance {
        true => Some(iss_props(ctx.firm.id).await?),
        false => None,
    };
    let nfse = match rights.admin {
        true => Some(nfse_props(&ctx.firm, &fiscal.legal_form).await?),
        false => None,
    };
    Ok(inertia::render(
        "Erp/Adm/Impostos/Config",
        props! {
            can_manage_finance => rights.finance,
            can_manage_profile => rights.profile,
            can_see_report => TaxPolicy::view(&user, ctx.firm.id).await,
            is_admin => rights.admin,
            fiscal => fiscal,
            profile => profile,
            iss => iss,
            nfse => nfse,
            firm => ctx.firm,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}
