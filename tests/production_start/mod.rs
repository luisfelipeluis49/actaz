//! What the first server depends on (#486, #450, ADR 0090): no demo data, a new firm, trusted proxies, seen warnings.

use std::collections::BTreeMap;

use laravel::db;

mod demo_accounts;
mod firm_command;
mod firm_invite;
mod hosts;
mod links;
mod proxies;
mod secret_links;
mod seeding;
mod settings;

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(ToString::to_string).collect()
}

/// The number of rows of every table, to prove that nothing was written.
async fn all_rows() -> laravel::Result<BTreeMap<String, i64>> {
    let rows = db::query!(
        "SELECT table_name::text, (xpath('/row/n/text()',
             query_to_xml(format('SELECT count(*) AS n FROM %I', table_name), false, true, '')))[1]::text::bigint
         FROM information_schema.tables WHERE table_schema = 'public' AND table_type = 'BASE TABLE'"
    )
    .select_as::<(String, i64)>()
    .await?;
    Ok(rows.into_iter().collect())
}
