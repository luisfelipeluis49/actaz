//! Taxes on the firm's own revenue (#72, ADR 0072): the tax profile, the monthly apuração, the append-only "conferido"
//! snapshots and the accountant CSV. ESTIMATES only: nothing here files, pays or talks to a government system.
//!
//! The regime (`firms.tax_regime`) and the revenue recognition (`firms.revenue_recognition`) stay on `firms`; the
//! profile holds only rates and due days. Revenue comes from the finance module: received money (cash basis) or
//! issued invoices and titles (accrual), always net of reimbursements, client funds, transfers and personal items.
//! A Simples Nacional month from 2027 is always by accrual. Credits come from the withholdings stored on issued
//! invoices, never from the profile. CBS, IBS and ISS follow the services of the month and the rules of the note
//! (`services::nfse`).

pub mod calc;

mod cash_basis_end;
mod closed;
mod computation;
mod confirmations;
mod presumido;
mod profile;
mod revenue;
mod simples;

pub use cash_basis_end::{Unreceived2026, unreceived_2026};
pub use closed::{Estimate, estimate};
pub(crate) use closed::{confirm_closing_tx, stored_estimate};
pub use computation::{
    Credits, Rbt12, SimplesInfo, TaxComputation, TaxLine, compute, current_month, month_label, parse_month, today,
};
pub use confirmations::{
    ConfirmationRow, TRIBUTE_LABELS, confirm, confirmation, confirmations, month_csv, parse_percent_bps,
    pseudonymize_member_in,
};
pub use profile::{FirmFiscal, ProfileUpdate, TaxProfile, firm_fiscal, profile, save_profile};

pub const SUBJECT_PROFILE: &str = "FirmTaxProfile";
pub const SUBJECT_CONFIRMATION: &str = "TaxPeriodConfirmation";

pub const REGIME_SIMPLES: &str = "simples_nacional";
pub const REGIME_PRESUMIDO: &str = "lucro_presumido";
pub const REGIME_MANUAL: &str = "lucro_real_manual";

/// Serializes cents as a JSON string, so a large amount never loses precision in the browser.
mod cents_str {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &i64, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&value.to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

mod opt_cents_str {
    use serde::{Deserialize, Deserializer, Serializer};

    #[allow(clippy::ref_option)]
    pub fn serialize<S: Serializer>(value: &Option<i64>, serializer: S) -> Result<S::Ok, S::Error> {
        match value {
            Some(value) => serializer.serialize_str(&value.to_string()),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<i64>, D::Error> {
        Option::<String>::deserialize(deserializer)?
            .map(|cents| cents.parse().map_err(serde::de::Error::custom))
            .transpose()
    }
}

pub fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = laravel::validation::InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

// ---------------------------------------------------------------------------------------------------------------------
// Firm facts and the profile
// ---------------------------------------------------------------------------------------------------------------------
