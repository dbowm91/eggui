//! Bounded automatic retry policy for ordinary bot wakes (Bots M023).

/// Number of automatic retry successors allowed before the wake line pauses.
/// Reconciled with the later Agents 004/005 four-attempt wake bound.
pub const BOT_WAKE_MAX_AUTOMATIC_RETRIES: i64 = 4;
// Retained for the Bots M023 policy tests. Runtime settlement uses the
// reconciled Agents 004/005 backoff in `continuity::retry_delay_ms`.
#[allow(dead_code)]
pub const BOT_WAKE_RETRY_BASE_MS: i64 = 60_000;
#[allow(dead_code)]
pub const BOT_WAKE_RETRY_CAP_MS: i64 = 30 * 60_000;

/// Known wake error codes map explicitly to retryable or terminal outcomes.
/// Unknown codes are intentionally not retryable and remain distinguishable.
pub fn retryable_wake_error(code: &str) -> Option<bool> {
    match code {
        "invalid_connection"
        | "provider_rate_limited"
        | "provider_timeout"
        | "provider_unreachable"
        | "provider_error"
        | "provider_malformed_response"
        | "interrupted" => Some(true),
        "owner"
        | "cancelled"
        | "budget_exhausted"
        | "dream_budget_exhausted"
        | "missing_secret"
        | "provider_unauthorized"
        | "provider_forbidden"
        | "provider_response_too_large"
        // Tools M005: a request-shape failure is terminal. Retrying a surface
        // that cannot be expressed would spend the daily allowance proving it.
        | "invalid_model"
        | "invalid_messages"
        | "invalid_tool_definition"
        | "tool_surface_too_large"
        | "request_too_large"
        | "invalid_request_options" => Some(false),
        _ => None,
    }
}

/// Delay after the Nth consecutive retryable failure, with saturating instant
/// arithmetic mirrored on the dream path. The first failure waits one minute.
/// Retained for the Bots M023 policy tests; runtime settlement uses the
/// reconciled Agents 004/005 backoff in `continuity::retry_delay_ms`.
#[allow(dead_code)]
pub fn retry_delay_ms(consecutive_failures: i64) -> i64 {
    if consecutive_failures <= 0 {
        return 0;
    }
    // The configured ceiling is reached by the sixth failure. Clamp before
    // shifting so even an adversarially large counter cannot wrap a signed bit.
    if consecutive_failures >= 6 {
        return BOT_WAKE_RETRY_CAP_MS;
    }
    let exponent = (consecutive_failures - 1) as u32;
    BOT_WAKE_RETRY_BASE_MS
        .saturating_mul(1_i64 << exponent)
        .min(BOT_WAKE_RETRY_CAP_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_codes_are_explicit_and_unknown_codes_are_not_retryable() {
        let cases = [
            ("invalid_connection", Some(true)),
            ("provider_rate_limited", Some(true)),
            ("provider_timeout", Some(true)),
            ("provider_unreachable", Some(true)),
            ("provider_error", Some(true)),
            ("provider_malformed_response", Some(true)),
            ("interrupted", Some(true)),
            ("owner", Some(false)),
            ("cancelled", Some(false)),
            ("budget_exhausted", Some(false)),
            ("dream_budget_exhausted", Some(false)),
            ("missing_secret", Some(false)),
            ("provider_unauthorized", Some(false)),
            ("provider_forbidden", Some(false)),
            ("provider_response_too_large", Some(false)),
            ("invalid_model", Some(false)),
            ("invalid_messages", Some(false)),
            ("invalid_tool_definition", Some(false)),
            ("tool_surface_too_large", Some(false)),
            ("request_too_large", Some(false)),
            ("invalid_request_options", Some(false)),
        ];
        for (code, expected) in cases {
            assert_eq!(retryable_wake_error(code), expected, "{code}");
        }
        assert_eq!(retryable_wake_error("future_provider_code"), None);
    }

    #[test]
    fn retry_delay_doubles_and_saturates_at_thirty_minutes() {
        assert_eq!(retry_delay_ms(0), 0);
        assert_eq!(retry_delay_ms(1), 60_000);
        assert_eq!(retry_delay_ms(2), 120_000);
        assert_eq!(retry_delay_ms(3), 240_000);
        assert_eq!(retry_delay_ms(4), 480_000);
        assert_eq!(retry_delay_ms(5), 960_000);
        assert_eq!(retry_delay_ms(6), BOT_WAKE_RETRY_CAP_MS);
        assert_eq!(retry_delay_ms(i64::MAX), BOT_WAKE_RETRY_CAP_MS);
    }
}
