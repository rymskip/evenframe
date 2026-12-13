//! The point in time a date validator compares. It spans every year a
//! JavaScript `Date` or a `chrono` value can hold, past the years of
//! `jiff::Timestamp`.

use jiff::civil::{Date, DateTime, Time};

const NANOS_PER_SECOND: i128 = 1_000_000_000;

/// Nanoseconds since the Unix epoch, negative before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Instant(i128);

impl Instant {
    /// `seconds` since the epoch, with `nanos` counted forward from there.
    pub fn new(seconds: i64, nanos: u32) -> Self {
        Instant(i128::from(seconds) * NANOS_PER_SECOND + i128::from(nanos))
    }

    /// `datetime` read as UTC.
    pub fn utc(datetime: DateTime) -> Self {
        let epoch = Date::constant(1970, 1, 1).to_datetime(Time::midnight());
        Instant(datetime.duration_since(epoch).as_nanos())
    }

    /// Midnight UTC, the instant JavaScript gives a date without a time.
    pub fn midnight(date: Date) -> Self {
        Self::utc(date.to_datetime(Time::midnight()))
    }

    /// The whole seconds since the epoch and the nanoseconds past them.
    /// `None` when the seconds do not fit.
    pub fn parts(self) -> Option<(i64, u32)> {
        let seconds = i64::try_from(self.0.div_euclid(NANOS_PER_SECOND)).ok()?;
        let nanos = u32::try_from(self.0.rem_euclid(NANOS_PER_SECOND)).ok()?;
        Some((seconds, nanos))
    }

    /// This instant `minutes` earlier.
    pub fn minutes_before(self, minutes: i32) -> Self {
        Instant(self.0 - i128::from(minutes) * 60 * NANOS_PER_SECOND)
    }
}

#[cfg(test)]
mod tests {
    use super::Instant;
    use jiff::civil::date;

    #[test]
    fn parts_count_forward_from_the_second_before() {
        assert_eq!(Instant::new(-1, 250).parts(), Some((-1, 250)));
        let before = Instant::utc(date(1969, 12, 31).at(23, 59, 59, 250));
        assert_eq!(before.parts(), Some((-1, 250)));
        assert!(before < Instant::midnight(date(1970, 1, 1)));
    }

    #[test]
    fn the_last_civil_second_is_an_instant() {
        let last = Instant::utc(date(9999, 12, 31).at(23, 59, 59, 0));
        assert_eq!(last.parts(), Some((253_402_300_799, 0)));
        assert!(last < last.minutes_before(-600));
    }
}
