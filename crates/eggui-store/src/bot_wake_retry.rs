//! Bounded automatic retry classification for ordinary bot wakes (Bots M023).

use super::continuity;

/// Number of automatic retry successors allowed before the wake line pauses.
/// Re-derived from the later Agents 004/005 wake bound in `continuity`.
pub const BOT_WAKE_MAX_AUTOMATIC_RETRIES: i64 = continuity::BOT_WAKE_MAX_RETRIES as i64;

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
}
