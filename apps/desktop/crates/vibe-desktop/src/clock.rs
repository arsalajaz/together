//! The time of day, the way this computer shows it.

/// "14:05" or "2:05 PM", from milliseconds since 1970.
#[cfg(target_os = "macos")]
pub fn time_of_day(ms: u64) -> String {
    use objc2_foundation::{NSDate, NSDateFormatter, NSDateFormatterStyle};
    let date = NSDate::dateWithTimeIntervalSince1970(ms as f64 / 1_000.0);
    NSDateFormatter::localizedStringFromDate_dateStyle_timeStyle(
        &date,
        NSDateFormatterStyle::NoStyle,
        NSDateFormatterStyle::ShortStyle,
    )
    .to_string()
}

/// "2026-12-19 at 14.05.09", the same in every language, as macOS names its screenshots.
#[cfg(target_os = "macos")]
pub fn for_file_names(ms: u64) -> String {
    use objc2_foundation::{NSDate, NSDateFormatter, NSLocale, NSString};
    let date = NSDate::dateWithTimeIntervalSince1970(ms as f64 / 1_000.0);
    let formatter = NSDateFormatter::new();
    // Without it, some languages would write other digits, or count other years.
    let locale = NSLocale::localeWithLocaleIdentifier(&NSString::from_str("en_US_POSIX"));
    formatter.setLocale(Some(&locale));
    formatter.setDateFormat(Some(&NSString::from_str("yyyy-MM-dd 'at' HH.mm.ss")));
    formatter.stringFromDate(&date).to_string()
}

#[cfg(target_os = "windows")]
pub fn for_file_names(ms: u64) -> String {
    let now = local(ms).unwrap_or_default();
    format!(
        "{:04}-{:02}-{:02} at {:02}.{:02}.{:02}",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
    )
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn for_file_names(ms: u64) -> String {
    ms.to_string()
}

/// The time in the zone of this computer.
#[cfg(target_os = "windows")]
fn local(ms: u64) -> Option<windows::Win32::Foundation::SYSTEMTIME> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTimeEx};
    /// Between 1601, where Windows begins to count, and 1970.
    const OFFSET_MS: u64 = 11_644_473_600_000;
    let ticks = ms.saturating_add(OFFSET_MS).saturating_mul(10_000);
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: every pointer is to a variable of this function that outlives the call.
    unsafe {
        FileTimeToSystemTime(&file, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTimeEx(None, &utc, &mut local).ok()?;
    }
    Some(local)
}

#[cfg(target_os = "windows")]
pub fn time_of_day(ms: u64) -> String {
    use windows::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
    use windows::core::PCWSTR;
    let Some(local) = local(ms) else {
        return String::new();
    };
    let mut text = [0_u16; 64];
    // SAFETY: every pointer is to a variable of this function that outlives the call.
    let length = unsafe {
        GetTimeFormatEx(
            PCWSTR::null(),
            TIME_NOSECONDS,
            Some(&local),
            PCWSTR::null(),
            Some(&mut text),
        )
    };
    // The length includes the zero at the end.
    let length = usize::try_from(length).unwrap_or(0).saturating_sub(1);
    String::from_utf16_lossy(&text[..length])
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn time_of_day(_: u64) -> String {
    String::new()
}

#[cfg(all(test, any(target_os = "macos", target_os = "windows")))]
mod tests {
    use super::*;

    /// Independent of the zone and the language of the computer that runs this.
    #[test]
    fn minutes_pass_and_a_day_later_it_is_the_same_time() {
        const DAY: u64 = 24 * 60 * 60 * 1_000;
        // In January: no zone changes its clocks between these days.
        let noon = 1_736_942_700_000;
        let text = time_of_day(noon);
        assert!(text.chars().any(char::is_numeric), "{text}");
        assert_eq!(text, time_of_day(noon + DAY));
        assert_eq!(text, time_of_day(noon + 20_000), "no seconds");
        assert_ne!(text, time_of_day(noon + 60_000));
    }

    #[test]
    fn names_of_files_have_the_whole_date_in_plain_digits() {
        let name = for_file_names(1_736_942_709_000);
        let shape: String = name
            .chars()
            .map(|c| if c.is_ascii_digit() { '0' } else { c })
            .collect();
        assert_eq!(shape, "0000-00-00 at 00.00.00");
        assert!(
            name.starts_with("2025-01-1") && name.ends_with(".09"),
            "{name}"
        );
    }
}
