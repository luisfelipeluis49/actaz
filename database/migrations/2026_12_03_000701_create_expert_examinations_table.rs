use laravel::db::AnyTransaction;

/// Court-ordered expert examinations (perícias) of a case (#30). Fees are integer cents (ADR 0008).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("expert_examinations", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("legal_case_id").constrained().cascade_on_delete();
            table.foreign_id("responsible_user_id").nullable();
            table.foreign(["responsible_user_id"]).references("users", ["id"]).null_on_delete();
            table.foreign_id("created_by_id").nullable();
            table.foreign(["created_by_id"]).references("users", ["id"]).null_on_delete();
            table.string("expert_name");
            table.string("specialty").nullable();
            table.date("appointment_order_date").nullable();
            table.timestamp("examination_at").nullable();
            table.string("examination_place").length(500).nullable();
            table.date("report_due_on").nullable();
            table.string("assistant_expert_name").nullable();
            table.big_integer("fee_cents").nullable();
            table.string("currency").default("BRL");
            table.string("status").default("appointed");
            table.text("notes").nullable();
            table.timestamps();

            table.index(["firm_id", "examination_at"]);
            table.index(["firm_id", "report_due_on"]);
            table.index(["firm_id", "legal_case_id"]);
        })
        .await
}
