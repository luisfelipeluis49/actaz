//! Taxes module (#72, ADR 0072): the firm's tax profile (rates and due days; regime and revenue recognition stay on
//! `firms`) and the append-only "conferido" snapshots of a month's estimated taxes. Estimates only.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // TODO(legal): the informational `orgao_publico` withholding default copies the company values; federal bodies may
    // follow a combined-rate regime (IN RFB 1.234/2012). Confirmed in the #81 round; informational only until then.
    // One profile row per firm, bumped by `revision`. Rates are integer basis points, money is integer cents.
    tx.query(
        "CREATE TABLE firm_tax_profiles (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL UNIQUE REFERENCES firms(id) ON DELETE CASCADE,
            simples_annex VARCHAR(3) NOT NULL DEFAULT 'IV',
            rbt12_override_cents BIGINT NULL,
            rbt12_override_month DATE NULL,
            iss_mode VARCHAR(20) NOT NULL DEFAULT 'aliquota',
            iss_rate_bps INTEGER NOT NULL DEFAULT 500,
            iss_fixed_per_professional_cents BIGINT NOT NULL DEFAULT 0,
            iss_professionals_count INTEGER NOT NULL DEFAULT 1,
            presumption_bps INTEGER NOT NULL DEFAULT 3200,
            irpj_bps INTEGER NOT NULL DEFAULT 1500,
            irpj_additional_bps INTEGER NOT NULL DEFAULT 1000,
            irpj_additional_threshold_cents BIGINT NOT NULL DEFAULT 2000000,
            csll_bps INTEGER NOT NULL DEFAULT 900,
            pis_bps INTEGER NOT NULL DEFAULT 65,
            cofins_bps INTEGER NOT NULL DEFAULT 300,
            das_due_day SMALLINT NOT NULL DEFAULT 20,
            darf_due_day SMALLINT NOT NULL DEFAULT 25,
            iss_due_day SMALLINT NOT NULL DEFAULT 10,
            withholding_defaults JSONB NOT NULL DEFAULT '{\"pessoa_juridica\":{\"irrf_bps\":150,\"csrf_bps\":465,\"iss_retido\":false},\"pessoa_fisica\":{\"irrf_bps\":0,\"csrf_bps\":0,\"iss_retido\":false},\"orgao_publico\":{\"irrf_bps\":150,\"csrf_bps\":465,\"iss_retido\":false}}'::jsonb,
            revision BIGINT NOT NULL DEFAULT 1,
            updated_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            CONSTRAINT firm_tax_profiles_annex_check CHECK (simples_annex IN ('III', 'IV', 'V')),
            CONSTRAINT firm_tax_profiles_rbt12_check CHECK (
                (rbt12_override_cents IS NULL AND rbt12_override_month IS NULL)
                OR (rbt12_override_cents >= 0 AND rbt12_override_month IS NOT NULL
                    AND extract(day FROM rbt12_override_month) = 1)
            ),
            CONSTRAINT firm_tax_profiles_iss_mode_check CHECK (iss_mode IN ('aliquota', 'fixo_profissional')),
            CONSTRAINT firm_tax_profiles_rates_check CHECK (
                iss_rate_bps BETWEEN 0 AND 500 AND presumption_bps BETWEEN 0 AND 10000
                AND irpj_bps BETWEEN 0 AND 10000 AND irpj_additional_bps BETWEEN 0 AND 10000
                AND csll_bps BETWEEN 0 AND 10000 AND pis_bps BETWEEN 0 AND 10000 AND cofins_bps BETWEEN 0 AND 10000
            ),
            CONSTRAINT firm_tax_profiles_amounts_check CHECK (
                iss_fixed_per_professional_cents >= 0 AND irpj_additional_threshold_cents >= 0
                AND iss_professionals_count BETWEEN 0 AND 1000
            ),
            CONSTRAINT firm_tax_profiles_due_days_check CHECK (
                das_due_day BETWEEN 1 AND 31 AND darf_due_day BETWEEN 1 AND 31 AND iss_due_day BETWEEN 1 AND 31
            ),
            CONSTRAINT firm_tax_profiles_revision_check CHECK (revision >= 1)
        )",
    )
    .statement()
    .await?;

    // Every firm always has its profile row, so the revision check can lock it. Same pattern as the finance categories.
    tx.query("INSERT INTO firm_tax_profiles (firm_id) SELECT id FROM firms ON CONFLICT DO NOTHING")
        .statement()
        .await?;
    tx.query(
        "CREATE FUNCTION seed_firm_tax_profile() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                INSERT INTO firm_tax_profiles (firm_id) VALUES (NEW.id) ON CONFLICT DO NOTHING;
                RETURN NEW;
            END;
        $$",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER firms_seed_tax_profile AFTER INSERT ON firms
         FOR EACH ROW EXECUTE FUNCTION seed_firm_tax_profile()",
    )
    .statement()
    .await?;

    // Append-only snapshots. A month may be conferido again after the data changed: that adds a higher `sequence`.
    // The rows hold aggregates only (no client names), so no erasure or export hook is needed beyond the actor.
    tx.query(
        "CREATE TABLE tax_period_confirmations (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            period_month DATE NOT NULL,
            sequence INTEGER NOT NULL,
            regime VARCHAR(24) NOT NULL,
            basis VARCHAR(12) NOT NULL,
            rule_version VARCHAR(32) NOT NULL,
            profile_revision BIGINT NOT NULL,
            gross_revenue_cents BIGINT NOT NULL,
            estimated_cents BIGINT NOT NULL,
            credits_cents BIGINT NOT NULL,
            net_due_cents BIGINT NOT NULL,
            computed JSONB NOT NULL,
            computed_sha256 VARCHAR(64) NOT NULL,
            confirmed_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            confirmed_by_pseudonym VARCHAR(64) NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, period_month, sequence),
            CONSTRAINT tax_confirmations_month_check CHECK (extract(day FROM period_month) = 1),
            CONSTRAINT tax_confirmations_sequence_check CHECK (sequence >= 1),
            CONSTRAINT tax_confirmations_regime_check CHECK (regime IN ('simples_nacional', 'lucro_presumido', 'lucro_real_manual')),
            CONSTRAINT tax_confirmations_basis_check CHECK (basis IN ('caixa', 'competencia')),
            CONSTRAINT tax_confirmations_amounts_check CHECK (
                gross_revenue_cents >= 0 AND estimated_cents >= 0 AND credits_cents >= 0 AND net_due_cents >= 0
            )
        )",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX tax_period_confirmations_month_idx ON tax_period_confirmations (firm_id, period_month, sequence DESC)")
        .statement()
        .await?;

    // Rows never change. The one exception is dropping the actor when a member is removed or deleted (the user id
    // becomes NULL and a pseudonym is recorded); every other column must stay identical.
    tx.query(
        "CREATE FUNCTION reject_tax_confirmation_mutation() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            IF TG_OP = 'UPDATE'
               AND OLD.confirmed_by_user_id IS NOT NULL AND NEW.confirmed_by_user_id IS NULL
               AND (to_jsonb(NEW) - 'confirmed_by_user_id' - 'confirmed_by_pseudonym')
                   = (to_jsonb(OLD) - 'confirmed_by_user_id' - 'confirmed_by_pseudonym') THEN
                RETURN NEW;
            END IF;
            RAISE EXCEPTION 'tax_period_confirmations is append-only';
        END;
        $$",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER tax_period_confirmations_append_only
         BEFORE UPDATE OR DELETE ON tax_period_confirmations
         FOR EACH ROW EXECUTE FUNCTION reject_tax_confirmation_mutation()",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER tax_period_confirmations_no_truncate
         BEFORE TRUNCATE ON tax_period_confirmations
         FOR EACH STATEMENT EXECUTE FUNCTION reject_tax_confirmation_mutation()",
    )
    .statement()
    .await?;
    Ok(())
}
