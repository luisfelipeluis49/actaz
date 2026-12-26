use laravel::db::Transaction;

/// Which versions of a fee agreement a new one takes the place of (#519, ADR 0099). Without a list it is every fee
/// before it, as it was until now, so no stored agreement changes its meaning.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE case_fee_agreements ADD COLUMN replaced_versions INTEGER[]
            CHECK (replaced_versions IS NULL OR (adds_to_previous IS FALSE AND cardinality(replaced_versions) > 0))",
        ANSWER_ONCE,
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

/// The function of 2026_12_25_005260. The one answer of an old version can name what it replaced.
const ANSWER_ONCE: &str = "CREATE OR REPLACE FUNCTION case_fee_agreement_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
    BEGIN
        IF current_setting('actaz.case_fee_key_rotation',true)='on'
           AND (to_jsonb(NEW)-'contract_reference_encrypted'-'retention_clause_encrypted') =
               (to_jsonb(OLD)-'contract_reference_encrypted'-'retention_clause_encrypted') THEN RETURN NEW; END IF;
        IF TG_OP='UPDATE' AND OLD.adds_to_previous IS NULL AND NEW.adds_to_previous IS NOT NULL
           AND (to_jsonb(NEW)-'adds_to_previous'-'replaced_versions') =
               (to_jsonb(OLD)-'adds_to_previous'-'replaced_versions') THEN RETURN NEW; END IF;
        RAISE EXCEPTION 'case fee agreements are append only';
    END; $$";
