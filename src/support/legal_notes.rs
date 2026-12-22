//! How a stored legal citation is shown. Some citations keep a `TODO(legal)` pointer for the final legal review
//! (AGENTS.md §6). The pointer stays in the database and in the seeders; people read "a confirmar" instead (#426).

use serde_json::Value;

const POINTER: &str = "TODO(legal)";
const TO_CONFIRM: &str = "a confirmar";

/// The citation in words a user understands: `Art. 62 (TODO(legal) L2)` reads `Art. 62 (a confirmar)`.
pub fn shown_citation(stored: &str) -> String {
    let mut parts = stored.split(POINTER);
    let mut shown = parts.next().unwrap_or_default().to_string();
    for after in parts {
        shown.push_str(TO_CONFIRM);
        match after.strip_prefix(": confirmar ") {
            Some(what) => {
                shown.push_str(": ");
                shown.push_str(what);
            }
            None => shown.push_str(without_item_number(after)),
        }
    }
    shown
}

/// Drops the number of the internal review list (` L2`) that may follow the pointer.
fn without_item_number(after: &str) -> &str {
    let Some(number) = after.strip_prefix(" L") else {
        return after;
    };
    let rest = number.trim_start_matches(|c: char| c.is_ascii_digit());
    if rest.len() == number.len() { after } else { rest }
}

/// A calculation as sent to a page: the same dates and steps, with each citation in the words of [`shown_citation`].
pub fn shown_calculation(mut calculation: Value) -> Value {
    let steps = calculation.get_mut("trail").and_then(Value::as_array_mut);
    for basis in steps
        .into_iter()
        .flatten()
        .filter_map(|step| step.get_mut("legal_basis"))
    {
        if let Some(stored) = basis.as_str() {
            *basis = Value::String(shown_citation(stored));
        }
    }
    calculation
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn every_stored_shape_reads_as_plain_portuguese() {
        let cases = [
            (
                "Lei 5.010/1966, Art. 62 (TODO(legal) L2)",
                "Lei 5.010/1966, Art. 62 (a confirmar)",
            ),
            (
                "Lei nº 9.497/1997 (Data Magna do Estado de São Paulo — TODO(legal) L11)",
                "Lei nº 9.497/1997 (Data Magna do Estado de São Paulo — a confirmar)",
            ),
            (
                "Ponto facultativo usual no STM — TODO(legal): confirmar portaria anual de 2027",
                "Ponto facultativo usual no STM — a confirmar: portaria anual de 2027",
            ),
            (
                "Portaria GP nº 1 (TODO(legal): confirmar lei municipal)",
                "Portaria GP nº 1 (a confirmar: lei municipal)",
            ),
            (
                "Portaria CNJ nº 551 — TODO(legal) L9",
                "Portaria CNJ nº 551 — a confirmar",
            ),
            ("TODO(legal) Lei nova", "a confirmar Lei nova"),
            ("Art. 219 CPC", "Art. 219 CPC"),
        ];
        for (stored, shown) in cases {
            assert_eq!(shown_citation(stored), shown);
        }
    }

    #[test]
    fn a_calculation_changes_only_in_its_citations() {
        let stored = json!({
            "fatal_date": "2027-02-17",
            "trail": [
                { "date": "2027-02-08", "kind": "skipped", "legal_basis": "Art. 62 (TODO(legal) L2)" },
                { "date": "2027-02-17", "kind": "fatal", "legal_basis": null },
            ],
        });
        let mut expected = stored.clone();
        expected["trail"][0]["legal_basis"] = json!("Art. 62 (a confirmar)");
        assert_eq!(shown_calculation(stored), expected);
        assert_eq!(shown_calculation(Value::Null), Value::Null);
    }
}
