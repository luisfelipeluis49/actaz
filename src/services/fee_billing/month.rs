use laravel::time::civil::Date;

/// A calendar month.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Month(i32);

impl Month {
    pub fn of(day: Date) -> Self {
        Self(i32::from(day.year()) * 12 + i32::from(day.month()) - 1)
    }

    /// Reads `yyyy-mm`, or the month of a `yyyy-mm-dd`.
    pub fn parse(text: &str) -> Option<Self> {
        let month = text.get(..7).filter(|_| matches!(text.len(), 7 | 10))?;
        let day = format!("{month}-01").parse::<Date>().ok()?;
        (2000..=2100).contains(&day.year()).then(|| Self::of(day))
    }

    fn day(self, day: i8) -> Date {
        laravel::time::civil::date((self.0 / 12) as i16, (self.0 % 12) as i8 + 1, day)
    }

    pub fn first_day(self) -> Date {
        self.day(1)
    }

    pub(super) fn last_day(self) -> Date {
        self.first_day().last_of_month()
    }

    pub(super) fn next(self) -> Self {
        Self(self.0 + 1)
    }

    pub(super) fn previous(self) -> Self {
        Self(self.0 - 1)
    }

    /// Every month from the first to the last one; none without a first one.
    pub(super) fn until(first: Option<Self>, last: Self) -> impl Iterator<Item = Self> {
        std::iter::successors(first, |month| Some(month.next())).take_while(move |month| *month <= last)
    }

    /// `2027-03`.
    pub fn code(self) -> String {
        self.first_day().to_string()[..7].to_owned()
    }

    /// `03/2027`.
    pub fn label(self) -> String {
        format!("{:02}/{}", self.0 % 12 + 1, self.0 / 12)
    }
}
