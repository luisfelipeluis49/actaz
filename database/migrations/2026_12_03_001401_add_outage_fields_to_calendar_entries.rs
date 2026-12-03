use laravel::db::AnyTransaction;

/// System-outage details on calendar entries (#98, item 6; Res. CNJ 185/2013 Art. 11). Nullable: existing outage
/// entries keep NULL in all three, which the engine treats as "a court act grants the extension", so they keep their
/// effect. Other entry types never use them.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("calendar_entries", |table| {
            table.integer("outage_daytime_minutes").nullable();
            table.boolean("outage_late_night").nullable();
            table.boolean("outage_extension_granted").nullable();
        })
        .await
}
