use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("contacts", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.string("contact_type");
            table.string("status");
            table.string("source");
            table.string("name");
            table.string("email").nullable();
            table.string("phone").nullable();
            table.string("subject").nullable();
            table.text("description").nullable();
            table.timestamp("lgpd_consent_at").nullable();
            table.timestamps();

            table.index(["firm_id", "contact_type"]);
        })
        .await?;

    tx.schema()
        .create("legal_cases", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("contact_id").nullable().constrained().null_on_delete();
            table.foreign_id("responsible_user_id").nullable();
            table.foreign(["responsible_user_id"]).references("users", ["id"]).null_on_delete();
            table.string("case_number").nullable();
            table.string("title");
            table.string("practice_area").nullable();
            table.string("court").nullable();
            table.boolean("is_sealed").default(false);
            table.string("status");
            table.big_integer("contracted_fee_cents").nullable();
            table.string("currency").default("BRL");
            table.timestamps();

            table.index(["firm_id", "status"]);
        })
        .await?;

    tx.schema()
        .create("tasks", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("legal_case_id").nullable().constrained().null_on_delete();
            table.foreign_id("assignee_id").nullable();
            table.foreign(["assignee_id"]).references("users", ["id"]).null_on_delete();
            table.string("area");
            table.string("title");
            table.text("description").nullable();
            table.string("status");
            table.date("due_on").nullable();
            table.timestamps();

            table.index(["firm_id", "area", "status"]);
        })
        .await?;

    tx.schema()
        .create("deadlines", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("legal_case_id").constrained().cascade_on_delete();
            table.foreign_id("assignee_id").nullable();
            table.foreign(["assignee_id"]).references("users", ["id"]).null_on_delete();
            table.string("kind");
            table.string("title");
            table.date("availability_date").nullable();
            table.date("publication_date").nullable();
            table.date("soft_deadline");
            table.date("fatal_deadline");
            table.timestamp("completed_at").nullable();
            table.timestamps();

            table.index(["firm_id", "fatal_deadline"]);
        })
        .await
}
