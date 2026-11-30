use std::time::{SystemTime, UNIX_EPOCH};

/// Returns `(compact_id, human_display)` in UTC, e.g. `("20261130-081530", "2026-11-30 08:15:30 UTC")`.
pub fn now_utc_pair() -> (String, String) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format_unix_utc(secs)
}

/// Returns today's UTC date formatted as `"YYYY-MM-DD"`.
pub fn today_utc_date() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (year, month, day, _, _, _) = decompose_unix_utc(secs);
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn format_unix_utc(total_secs: u64) -> (String, String) {
    let (year, month, day, hour, minute, second) = decompose_unix_utc(total_secs);
    let compact = format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}");
    let display = format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC");
    (compact, display)
}

/// Howard Hinnant's `civil_from_days` algorithm (exact across all Gregorian dates).
fn decompose_unix_utc(total_secs: u64) -> (i32, u32, u32, u32, u32, u32) {
    let days = (total_secs / 86_400) as i64;
    let rem = (total_secs % 86_400) as u32;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;

    (year, m, d, hour, minute, second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_known_utc_timestamp_accurately() {
        // 2026-11-30 00:00:00 UTC = 1795996800
        let (compact, display) = format_unix_utc(1_795_996_800);
        assert_eq!(compact, "20261130-000000");
        assert_eq!(display, "2026-11-30 00:00:00 UTC");
    }
}
