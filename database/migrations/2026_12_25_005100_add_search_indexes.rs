use laravel::db::Transaction;

/// Search without accents or case (#519). `funnel_stage_name_key` (migration `000700`) is the one way to compare
/// such text; these functions put together what each search reads, so that the query and its index say the same.
/// Without `pg_trgm` there is no index and the search still works.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "CREATE FUNCTION legal_case_search_key(title TEXT, case_number TEXT, subject TEXT, opposing_party TEXT)
            RETURNS TEXT LANGUAGE sql IMMUTABLE PARALLEL SAFE
            RETURN funnel_stage_name_key(
                coalesce(title, '') || ' ' || coalesce(case_number, '') || ' '
                || regexp_replace(coalesce(case_number, ''), '[^0-9]', '', 'g') || ' '
                || coalesce(subject, '') || ' ' || coalesce(opposing_party, ''))",
        "CREATE FUNCTION contact_search_key(name TEXT, email TEXT, phone TEXT)
            RETURNS TEXT LANGUAGE sql IMMUTABLE PARALLEL SAFE
            RETURN funnel_stage_name_key(
                coalesce(name, '') || ' ' || coalesce(email, '') || ' ' || coalesce(phone, '') || ' '
                || regexp_replace(coalesce(phone, ''), '[^0-9]', '', 'g'))",
        "DO $migration$
        DECLARE
            trgm_schema TEXT;
        BEGIN
            SELECT extnamespace::regnamespace::text INTO trgm_schema FROM pg_extension WHERE extname = 'pg_trgm';
            IF trgm_schema IS NULL THEN
                RETURN;
            END IF;
            EXECUTE format('CREATE INDEX legal_cases_search ON legal_cases USING gin
                (legal_case_search_key(title::text, case_number::text, subject::text, opposing_party::text)
                    %s.gin_trgm_ops) WHERE NOT is_sealed', trgm_schema);
            EXECUTE format('CREATE INDEX contacts_name_search ON contacts USING gin
                (funnel_stage_name_key(name::text) %s.gin_trgm_ops)', trgm_schema);
            EXECUTE format('CREATE INDEX contacts_search ON contacts USING gin
                (contact_search_key(name::text, email::text, phone::text) %s.gin_trgm_ops)', trgm_schema);
        END $migration$",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
