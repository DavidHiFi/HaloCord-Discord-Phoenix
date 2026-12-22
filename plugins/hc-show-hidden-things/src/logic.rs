//! Show Hidden Things' plain parts: reading Discord's times and saying how long is left.

pub const INVITES_DISABLED: &str = "INVITES_DISABLED";

fn digits(text: &str) -> Option<i64> {
    (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse().ok())?
}

/// Days from 1970-01-01 to the given date, for the proleptic Gregorian calendar.
const fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let of_era = year - era * 400;
    let month_index = if month > 2 { month - 3 } else { month + 9 };
    let of_year = (153 * month_index + 2) / 5 + day - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_era_days - 719_468
}

/// Milliseconds since 1970 for a Discord time like `2026-12-11T10:00:00.000000+00:00`.
pub fn parse_time(text: &str) -> Option<u64> {
    let text = text.trim();
    let (date, rest) = text.split_once('T')?;
    let mut date = date.split('-');
    let year = digits(date.next()?)?;
    let month = digits(date.next()?)?;
    let day = digits(date.next()?)?;
    let (clock, offset_ms) = if let Some(clock) = rest.strip_suffix('Z') {
        (clock, 0)
    } else {
        let at = rest.rfind(['+', '-'])?;
        let (clock, offset) = rest.split_at(at);
        let sign = if offset.starts_with('-') { -1 } else { 1 };
        let (hours, minutes) = offset[1..].split_once(':').unwrap_or((&offset[1..], "0"));
        (
            clock,
            sign * (digits(hours)? * 60 + digits(minutes)?) * 60_000,
        )
    };
    let (clock, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    let mut clock = clock.split(':');
    let hour = digits(clock.next()?)?;
    let minute = digits(clock.next()?)?;
    let second = clock.next().map_or(Some(0), digits)?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let millis = if fraction.is_empty() {
        0
    } else {
        digits(fraction)?;
        digits(&format!("{:0<3}", fraction.get(..3).unwrap_or(fraction)))?
    };
    let total = days_from_civil(year, month, day) * 86_400_000
        + ((hour * 60 + minute) * 60 + second) * 1000
        + millis
        - offset_ms;
    u64::try_from(total).ok()
}

/// How long is left until `until`, like `2h 5m`, or `None` once it has passed.
pub fn left(until: u64, now: u64) -> Option<String> {
    let minutes = until
        .checked_sub(now)
        .filter(|ms| *ms > 0)?
        .div_ceil(60_000);
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    Some(match (days, hours) {
        (0, 0) => format!("{minutes}m"),
        (0, _) => format!("{hours}h {minutes}m"),
        _ => format!("{days}d {hours}h"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_discord_times() {
        assert_eq!(parse_time("1970-01-01T00:00:00+00:00"), Some(0));
        assert_eq!(
            parse_time("2026-12-11T23:59:59.000000+00:00"),
            Some(1_797_033_599_000)
        );
        assert_eq!(
            parse_time("2026-12-11T23:59:59.5Z"),
            Some(1_797_033_599_500)
        );
        assert_eq!(
            parse_time("2026-12-12T09:59:59.123+10:00"),
            Some(1_797_033_599_123)
        );
        assert_eq!(parse_time("not a time"), None);
        assert_eq!(parse_time("2026-13-01T00:00:00Z"), None);
    }

    #[test]
    fn says_what_is_left() {
        assert_eq!(left(1_000, 1_000), None);
        assert_eq!(left(0, 5), None);
        assert_eq!(left(61_000, 0), Some("2m".to_owned()));
        assert_eq!(left(7_500_000, 0), Some("2h 5m".to_owned()));
        assert_eq!(
            left(3 * 86_400_000 + 3_600_000, 0),
            Some("3d 1h".to_owned())
        );
    }
}
