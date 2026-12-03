use laravel::db::AnyTransaction;

/// IANA time zone of a court and of a court unit (#103, G1; CPC Art. 213 parágrafo único: "O horário vigente no
/// juízo perante o qual o ato deve ser praticado será considerado para fins de atendimento do prazo."). Nullable:
/// a unit without one uses its parent's, then the court's, then `America/Sao_Paulo`.
///
/// Rows seeded before this migration are filled here, because the seeder never updates an existing court or unit:
/// the TJSP, TRF3 and TRT2 seats are in São Paulo, and the TRF3's Turma Regional de Mato Grosso do Sul in Campo
/// Grande (UTC−4, no daylight saving time).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("courts", |table| {
            table.string("time_zone").length(64).nullable();
        })
        .await?;
    tx.schema()
        .alter("court_units", |table| {
            table.string("time_zone").length(64).nullable();
        })
        .await?;

    tx.query(
        "UPDATE courts SET time_zone = 'America/Sao_Paulo' \
         WHERE time_zone IS NULL AND (segment, tribunal_code) IN ((8, 26), (4, 3), (5, 2))",
    )
    .statement()
    .await?;
    tx.query(
        "UPDATE court_units SET time_zone = 'America/Campo_Grande' \
         WHERE time_zone IS NULL AND external_code = 'trf3-turma-ms'",
    )
    .statement()
    .await?;

    Ok(())
}
