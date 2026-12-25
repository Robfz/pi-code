//! Numbers and times as text, like `packages/web/src/lib/time.ts`.

use jiff::Timestamp;
use jiff::tz::TimeZone;

/// Dollars, precise enough for small amounts.
pub fn cost(cost: f64) -> String {
    if cost < 1. { format!("${cost:.3}") } else { format!("${cost:.2}") }
}

/// A token count: `1.2k`, `34k`, `1.1M`.
pub fn tokens(tokens: f64) -> String {
    match tokens {
        ..1_000. => tokens.to_string(),
        ..10_000. => format!("{:.1}k", tokens / 1_000.),
        ..1_000_000. => format!("{}k", (tokens / 1_000.).round()),
        _ => format!("{:.1}M", tokens / 1_000_000.),
    }
}

/// "just now", "5m ago", "3h ago", "2d ago", then a date. Both are epoch ms.
pub fn relative_time(then: i64, now: f64) -> String {
    let now = now as i64;
    let round = |value: i64, unit: i64| (value + unit / 2) / unit;
    let seconds = round((now - then).max(0), 1000);
    if seconds < 45 {
        return "just now".into();
    }
    let minutes = round(seconds, 60);
    if minutes < 60 {
        return format!("{minutes}m ago");
    }
    let hours = round(minutes, 60);
    if hours < 24 {
        return format!("{hours}h ago");
    }
    let days = round(hours, 24);
    if days < 7 {
        return format!("{days}d ago");
    }
    let date = |ms| Timestamp::from_millisecond(ms).unwrap_or_default().to_zoned_datetime(TimeZone::system());
    let (then, now) = (date(then), date(now));
    let format = if then.year() == now.year() { "%b %-d" } else { "%b %-d, %Y" };
    then.strftime(format).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn costs_and_tokens() {
        assert_eq!([0., 0.0421, 1.284].map(cost), ["$0.000", "$0.042", "$1.28"]);
        let counts = [0., 999., 1_234., 34_500., 1_240_000.];
        assert_eq!(counts.map(tokens), ["0", "999", "1.2k", "35k", "1.2M"]);
    }

    #[test]
    fn relative_times() {
        let now = "2026-06-15T12:00:00Z".parse::<Timestamp>().unwrap().as_millisecond();
        let ago = |seconds: i64| relative_time(now - seconds * 1000, now as f64);
        assert_eq!(ago(-5), "just now");
        assert_eq!(ago(44), "just now");
        assert_eq!(ago(45), "1m ago");
        assert_eq!(ago(90 * 60), "2h ago");
        assert_eq!(ago(36 * 3600), "2d ago");
        assert_eq!(ago(10 * 86400), "Jun 5");
        assert_eq!(ago(300 * 86400), "Aug 19, 2025");
    }
}
