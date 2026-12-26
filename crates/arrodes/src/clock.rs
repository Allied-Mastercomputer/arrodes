//! The time, as it stands in file names.

/// The local time, such as `2026-12-26 14.05.09`: it sorts by itself and every file system takes it.
#[must_use]
pub fn stamp() -> String {
    jiff::Zoned::now().strftime("%Y-%m-%d %H.%M.%S").to_string()
}
