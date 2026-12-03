//! Audit of the DJEN caderno reconciliation (#89), for administrators (`law.publications.audit`).

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{CadernoRun, CadernoRunPolicy, User};

const LIMIT: u64 = 200;

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CadernoRunPolicy::view_any, ctx.firm.id).await?;

    let runs = CadernoRun::query()
        .filter(CadernoRun::firm_id.eq(ctx.firm.id))
        .order_by(CadernoRun::caderno_date.desc())
        .order_by(CadernoRun::id.desc())
        .limit(LIMIT)
        .get()
        .await?;

    Ok(inertia::render(
        "Erp/Law/Publications/Cadernos",
        props! {
            firm => ctx.firm,
            runs => runs,
        },
    )
    .without_ssr())
}
