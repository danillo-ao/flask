//! Calendar text for timestamps. No clock and no time zone lookup: callers pass the UTC offset.

/// `(year, month, day, seconds of day, milliseconds)` of `ms` since the epoch, shifted by `offset_secs`.
fn civil(ms: i64, offset_secs: i32) -> (i64, i64, i64, i64, i64) {
    let ms = ms + i64::from(offset_secs) * 1000;
    let (secs, milli) = (ms.div_euclid(1000), ms.rem_euclid(1000));
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Days to civil date (H. Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d, rem, milli)
}

/// `HH:MM:SS.mmm` of `ms` since the epoch, at `offset_secs` from UTC.
pub fn clock(ms: i64, offset_secs: i32) -> String {
    let (.., rem, milli) = civil(ms, offset_secs);
    format!("{:02}:{:02}:{:02}.{milli:03}", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// ISO 8601 with milliseconds and the offset (`Z` for UTC).
pub fn iso8601(ms: i64, offset_secs: i32) -> String {
    let (y, m, d, rem, milli) = civil(ms, offset_secs);
    let zone = match offset_secs {
        0 => "Z".to_string(),
        o => format!("{}{:02}:{:02}", if o < 0 { '-' } else { '+' }, o.abs() / 3600, o.abs() % 3600 / 60),
    };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{milli:03}{zone}", rem / 3600, rem % 3600 / 60, rem % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_with_the_offset() {
        // 2026-12-21T17:01:08.114Z
        let ms = 1_797_872_468_114;
        assert_eq!(iso8601(ms, 0), "2026-12-21T17:01:08.114Z");
        assert_eq!(iso8601(ms, -3 * 3600), "2026-12-21T14:01:08.114-03:00");
        assert_eq!(clock(ms, -3 * 3600), "14:01:08.114");
        assert_eq!(iso8601(0, 5 * 3600 + 1800), "1970-01-01T05:30:00.000+05:30");
    }
}
