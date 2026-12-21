use std::time::{Duration, Instant};

fn backoff(attempt: u32) -> Duration {
    Duration::from_millis(100 * 2u64.pow(attempt.min(8)))
}

fn redact(line: &str) -> String {
    line.split_whitespace()
        .map(|field| {
            if field.starts_with("password=") || field.starts_with("token=") {
                "[redacted]"
            } else {
                field
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn evict_expired(records: &mut Vec<(String, Instant)>, now: Instant) {
    records.retain(|(_, deadline)| *deadline > now);
}

fn fahrenheit(celsius: f64) -> f64 {
    celsius * 9.0 / 5.0 + 32.0
}

fn reverse_words(text: &str) -> String {
    text.split_whitespace().rev().collect::<Vec<_>>().join(" ")
}
