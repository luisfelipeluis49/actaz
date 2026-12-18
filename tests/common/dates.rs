/// A civil date from `YYYY-MM-DD`, for hand-derived expectations.
pub fn d(s: &str) -> laravel::time::civil::Date {
    s.parse().expect("valid test date")
}
