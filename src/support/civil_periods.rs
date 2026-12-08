use laravel::time::{ToSpan, civil};

/// Civil Code art. 132 §3º: use the same day number or the following day
/// when the destination month lacks that number.
pub fn add_months_cc132(date: civil::Date, months: i64) -> civil::Date {
    let Ok(shifted) = date.checked_add(months.months()) else {
        return if months < 0 { civil::Date::MIN } else { civil::Date::MAX };
    };
    if shifted.day() == date.day() {
        shifted
    } else {
        shifted.tomorrow().unwrap_or(civil::Date::MAX)
    }
}

/// Civil Code art. 132 §3º applies the same rule to years.
pub fn add_years_cc132(date: civil::Date, years: i64) -> civil::Date {
    add_months_cc132(date, years.saturating_mul(12))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Civil Code art. 132 §3º preserves the day number and rolls past short months.
    #[test]
    fn civil_periods() {
        let date = |value: &str| value.parse::<civil::Date>().expect("civil date");
        for (start, end) in [
            ("2027-03-15", "2027-09-15"),
            ("2027-04-30", "2027-10-30"),
            ("2027-08-31", "2028-03-01"),
        ] {
            assert_eq!(add_months_cc132(date(start), 6), date(end));
        }
        for (start, end) in [("2027-05-20", "2032-05-20"), ("2028-02-29", "2033-03-01")] {
            assert_eq!(add_years_cc132(date(start), 5), date(end));
        }
    }
}
