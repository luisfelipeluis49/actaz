use laravel::db::AnyTransaction;

/// Sealed cases (#28, Art. 189 CPC, ADR 0014). New columns are nullable so existing rows, factories and
/// parallel branches keep working. `case_members` is the allow-list of a sealed case.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("legal_cases", |table| {
            // Encrypted JSON (APP_KEY, AES-256) of title, case number, subject, opposing party and description.
            table.text("sealed_text").nullable();
            // Keyed HMAC-SHA256 blind index of the CNJ number, for exact lookups without plaintext.
            table.string("case_number_index").length(64).nullable();

            table.index(["firm_id", "case_number_index"]);
        })
        .await?;

    tx.schema()
        .create("case_members", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("legal_case_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("added_by_id").nullable();
            table.foreign(["added_by_id"]).references("users", ["id"]).null_on_delete();
            table.timestamps();

            table.unique(["legal_case_id", "user_id"]);
            table.index(["firm_id", "user_id"]);
        })
        .await
}
