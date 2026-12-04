use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE profiles ADD UNIQUE (id, name)",
        "ALTER TABLE firm_user ADD COLUMN supervision_kind TEXT,
            ADD COLUMN supervisor_membership_id BIGINT,
            ADD COLUMN profile_name TEXT,
            ADD FOREIGN KEY (profile_id, profile_name) REFERENCES profiles(id, name),
            ADD FOREIGN KEY (firm_id, supervisor_membership_id) REFERENCES firm_user(firm_id, id)
                ON DELETE SET NULL (supervisor_membership_id),
            ADD CHECK (supervisor_membership_id IS NULL OR
                (supervisor_membership_id <> id AND supervision_kind IS NOT NULL))",
        "UPDATE firm_user AS member SET profile_name = profile.name,
            supervision_kind = CASE WHEN profile.name = 'SupervisedLawyer' THEN 'estagiario' END
            FROM profiles AS profile WHERE profile.id = member.profile_id",
        "ALTER TABLE firm_user ALTER COLUMN profile_name SET NOT NULL,
            ADD CHECK ((profile_name = 'SupervisedLawyer') = (supervision_kind IS NOT NULL)),
            ADD CHECK (supervision_kind IN ('estagiario', 'advogado_supervisionado'))",
        "CREATE INDEX firm_user_supervisor ON firm_user (firm_id, supervisor_membership_id)
            WHERE supervisor_membership_id IS NOT NULL",
        "CREATE FUNCTION check_membership_supervision() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            SELECT name INTO NEW.profile_name FROM profiles WHERE id = NEW.profile_id;
            IF TG_OP = 'UPDATE' AND NEW.profile_id <> OLD.profile_id
                AND NEW.profile_name <> 'SupervisedLawyer' THEN
                NEW.supervision_kind := NULL;
                NEW.supervisor_membership_id := NULL;
            END IF;
            IF NEW.supervisor_membership_id IS NOT NULL THEN
                PERFORM 1 FROM firm_user
                WHERE firm_id = NEW.firm_id AND id = NEW.supervisor_membership_id
                    AND active AND removed_at IS NULL AND profile_name IN ('Administrator', 'AutonomousLawyer')
                FOR SHARE;
                IF NOT FOUND THEN RAISE EXCEPTION 'Ineligible supervisor' USING ERRCODE = '23514'; END IF;
            END IF;
            RETURN NEW;
         END;
         $$",
        "CREATE TRIGGER firm_user_check_supervision BEFORE INSERT OR UPDATE OF
            profile_id, profile_name, firm_id, supervision_kind, supervisor_membership_id ON firm_user
            FOR EACH ROW EXECUTE FUNCTION check_membership_supervision()",
        "ALTER TABLE opportunities ADD COLUMN assistant_membership_id BIGINT,
            ADD FOREIGN KEY (firm_id, assistant_membership_id) REFERENCES firm_user(firm_id, id)
                ON DELETE SET NULL (assistant_membership_id),
            ADD CHECK (assistant_membership_id IS NULL OR responsible_member_id IS NOT NULL)",
        "CREATE INDEX opportunities_assistant ON opportunities (firm_id, assistant_membership_id)
            WHERE assistant_membership_id IS NOT NULL",
        "CREATE FUNCTION check_opportunity_assistant() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF TG_OP = 'UPDATE' AND NEW.responsible_member_id IS DISTINCT FROM OLD.responsible_member_id
                AND NEW.assistant_membership_id IS NOT DISTINCT FROM OLD.assistant_membership_id THEN
                NEW.assistant_membership_id := NULL;
            END IF;
            IF NEW.assistant_membership_id IS NOT NULL AND
                (TG_OP = 'INSERT' OR NEW.assistant_membership_id IS DISTINCT FROM OLD.assistant_membership_id
                    OR NEW.responsible_member_id IS DISTINCT FROM OLD.responsible_member_id
                    OR NEW.firm_id IS DISTINCT FROM OLD.firm_id) THEN
                PERFORM 1 FROM firm_user
                WHERE firm_id = NEW.firm_id AND id = NEW.assistant_membership_id
                    AND active AND removed_at IS NULL AND profile_name = 'SupervisedLawyer'
                    AND supervisor_membership_id = NEW.responsible_member_id
                FOR SHARE;
                IF NOT FOUND THEN RAISE EXCEPTION 'Ineligible assistant' USING ERRCODE = '23514'; END IF;
            END IF;
            RETURN NEW;
         END;
         $$",
        "CREATE TRIGGER opportunities_check_assistant BEFORE INSERT OR UPDATE OF
            responsible_member_id, assistant_membership_id, firm_id ON opportunities
            FOR EACH ROW EXECUTE FUNCTION check_opportunity_assistant()",
        "CREATE FUNCTION clear_crm_supervision() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF OLD.profile_id <> NEW.profile_id OR NOT NEW.active OR NEW.removed_at IS NOT NULL THEN
                UPDATE firm_user SET supervisor_membership_id = NULL, updated_at = now()
                WHERE firm_id = NEW.firm_id AND supervisor_membership_id = NEW.id;
            END IF;
            IF OLD.supervisor_membership_id IS DISTINCT FROM NEW.supervisor_membership_id
                OR OLD.profile_id <> NEW.profile_id OR NOT NEW.active OR NEW.removed_at IS NOT NULL THEN
                UPDATE opportunities SET assistant_membership_id = NULL, updated_at = now()
                WHERE firm_id = NEW.firm_id AND assistant_membership_id = NEW.id;
            END IF;
            RETURN NEW;
         END;
         $$",
        "CREATE TRIGGER firm_user_clear_crm_supervision AFTER UPDATE OF
            active, removed_at, profile_id, supervisor_membership_id ON firm_user
            FOR EACH ROW EXECUTE FUNCTION clear_crm_supervision()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
