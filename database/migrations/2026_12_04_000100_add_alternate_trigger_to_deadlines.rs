use laravel::db::AnyTransaction;

/// The portal intimation of the same act when it also came through the DJEN (#103, F3; Tema 1.180 STJ × Res. CNJ
/// 455/2022). Both nullable: every deadline stored before has a single trigger and keeps its calculation.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("deadlines", |table| {
            table.string("alternate_trigger_kind").length(40).nullable();
            table.date("alternate_trigger_date").nullable();
        })
        .await
}
