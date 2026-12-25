//! Numbers as text, like `packages/web/src/lib/time.ts`.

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

#[cfg(test)]
mod tests {
    #[test]
    fn costs_and_tokens() {
        assert_eq!([0., 0.0421, 1.284].map(super::cost), ["$0.000", "$0.042", "$1.28"]);
        let counts = [0., 999., 1_234., 34_500., 1_240_000.];
        assert_eq!(counts.map(super::tokens), ["0", "999", "1.2k", "35k", "1.2M"]);
    }
}
