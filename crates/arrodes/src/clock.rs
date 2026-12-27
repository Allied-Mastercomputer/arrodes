//! The time, as it stands in file names.

/// The local time, such as `2026-12-26 14.05.09`: it sorts by itself and every file system takes it.
#[must_use]
pub fn stamp() -> String {
    jiff::Zoned::now().strftime("%Y-%m-%d %H.%M.%S").to_string()
}

/// The same without the day and the seconds, such as `14:05`, for a person to read.
#[must_use]
pub fn time_of_day() -> String {
    jiff::Zoned::now().strftime("%H:%M").to_string()
}
