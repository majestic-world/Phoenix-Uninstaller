//! Calendar dates in the local time zone, without a date-time dependency.

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Time::FileTimeToSystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    year: i32,
    month: u8,
    day: u8,
}

impl Date {
    /// A valid Gregorian date, or `None`.
    pub fn new(year: i32, month: u8, day: u8) -> Option<Self> {
        let valid = (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month);
        valid.then_some(Self { year, month, day })
    }

    /// Parses the `YYYYMMDD` form used by `InstallDate`.
    pub fn parse_compact(value: &str) -> Option<Self> {
        let value = value.trim();
        if value.len() != 8 || !value.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Self::new(
            value[..4].parse().ok()?,
            value[4..6].parse().ok()?,
            value[6..].parse().ok()?,
        )
    }

    pub fn year(self) -> i32 {
        self.year
    }

    pub fn month(self) -> u8 {
        self.month
    }

    pub fn day(self) -> u8 {
        self.day
    }

    /// Days since 1970-01-01 (proleptic Gregorian).
    pub fn days_since_epoch(self) -> i64 {
        let year = i64::from(self.year) - i64::from(self.month <= 2);
        let era = year.div_euclid(400);
        let year_of_era = year - era * 400;
        let month = i64::from(self.month);
        let day_of_year =
            (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * 146_097 + day_of_era - 719_468
    }

    /// Whole days from `self` to `later` (negative when `later` is earlier).
    pub fn days_until(self, later: Date) -> i64 {
        later.days_since_epoch() - self.days_since_epoch()
    }

    /// Today in the local time zone.
    pub fn today() -> Self {
        // SAFETY: GetLocalTime only writes the returned struct.
        Self::from_system_time(unsafe { GetLocalTime() })
            .expect("the system clock returns a valid date")
    }

    /// Converts a UTC `FILETIME` to the local calendar date.
    pub(crate) fn from_file_time(time: FILETIME) -> Option<Self> {
        let mut local = FILETIME::default();
        let mut system = SYSTEMTIME::default();
        // SAFETY: both calls only read/write the stack values passed in.
        unsafe {
            FileTimeToLocalFileTime(&time, &mut local).ok()?;
            FileTimeToSystemTime(&local, &mut system).ok()?;
        }
        Self::from_system_time(system)
    }

    fn from_system_time(time: SYSTEMTIME) -> Option<Self> {
        Self::new(i32::from(time.wYear), time.wMonth as u8, time.wDay as u8)
    }
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
