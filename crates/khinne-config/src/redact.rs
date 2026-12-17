#![forbid(unsafe_code)]
//! Secret masking helpers. Logs must never contain raw phone numbers, tokens
//! or API keys, so every boundary that logs config uses these helpers.

/// Mask a phone number, keeping a short prefix and suffix for correlation.
///
/// ```
/// assert_eq!(khinne_config::redact::mask_phone("6281234567890"), "6281*****7890");
/// ```
#[must_use]
pub fn mask_phone(value: &str) -> String {
    let digits: Vec<char> = value.chars().collect();
    if digits.len() <= 8 {
        return "*".repeat(digits.len());
    }
    let head: String = digits.iter().take(4).collect();
    let tail: String = digits.iter().skip(digits.len() - 4).collect();
    let middle = "*".repeat(digits.len() - 8);
    format!("{head}{middle}{tail}")
}

/// Mask an opaque secret (token, API key, session blob).
///
/// ```
/// assert_eq!(khinne_config::redact::mask_secret("abcdef123456"), "abc***456");
/// ```
#[must_use]
pub fn mask_secret(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    if chars.len() <= 8 {
        return "*".repeat(chars.len());
    }
    let head: String = chars.iter().take(3).collect();
    let tail: String = chars.iter().skip(chars.len() - 3).collect();
    format!("{head}***{tail}")
}

/// Redact a value when its key looks sensitive, otherwise return it unchanged.
#[must_use]
pub fn redact_env_value(key: &str, value: &str) -> String {
    let lower = key.to_ascii_lowercase();
    let sensitive = ["token", "secret", "key", "password", "passwd", "auth"]
        .iter()
        .any(|needle| lower.contains(needle));
    if sensitive {
        mask_secret(value)
    } else if lower.contains("phone") || lower.contains("owner") || lower.contains("number") {
        mask_phone(value)
    } else {
        value.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_keeps_edges() {
        assert_eq!(mask_phone("6281234567890"), "6281*****7890");
        assert_eq!(mask_phone("1234"), "****");
    }

    #[test]
    fn secret_keeps_short_edges() {
        assert_eq!(mask_secret("abcdef123456"), "abc***456");
        assert_eq!(mask_secret("short"), "*****");
        assert_eq!(mask_secret(""), "");
    }

    #[test]
    fn env_redaction_by_key_name() {
        assert_eq!(redact_env_value("WA_TOKEN", "abcdef123456"), "abc***456");
        assert_eq!(
            redact_env_value("OWNER_PHONE", "6281234567890"),
            "6281*****7890"
        );
        assert_eq!(redact_env_value("PREFIX", "!"), "!");
    }
}
