//! URLs, query strings and percent encoding for the Last.fm web service.

/// Base URL of the Last.fm web service.
pub const DEFAULT_BASE_URL: &str = "https://ws.audioscrobbler.com/2.0/";

/// Returns whether `value` is an absolute `http` or `https` URL.
///
/// # Parameters
///
/// - `value`: the URL to inspect.
///
/// # Returns
///
/// `true` when the value starts with `http://` or `https://` and names a host.
pub fn is_http_url(value: &str) -> bool {
    let rest = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"));

    match rest {
        Some(rest) => {
            let host = rest.split('/').next().unwrap_or_default();
            !host.is_empty()
        }
        None => false,
    }
}

/// Trims a configured base URL.
///
/// # Parameters
///
/// - `value`: a base URL as the administrator stored it.
///
/// # Returns
///
/// The value without surrounding whitespace or trailing slashes, so a path can
/// be appended with a single separator.
pub fn normalize_base_url(value: &str) -> String {
    value.trim().trim_end_matches('/').to_string()
}

/// Percent-encodes one query value.
///
/// # Parameters
///
/// - `value`: the text to encode.
///
/// # Returns
///
/// The text with every byte outside the RFC 3986 unreserved set written as
/// `%XX`, using upper-case hex digits.
///
/// # Example
///
/// ```text
/// encode_component("a b") == "a%20b"
/// ```
pub fn encode_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());

    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            _ => {
                encoded.push('%');
                encoded.push(hex_digit(byte >> 4));
                encoded.push(hex_digit(byte & 0x0f));
            }
        }
    }

    encoded
}

/// Encodes parameters as a query string.
///
/// # Parameters
///
/// - `params`: name and value pairs, in the order they should appear.
///
/// # Returns
///
/// The pairs joined with `&`, with both names and values percent-encoded.
pub fn query_string(params: &[(String, String)]) -> String {
    params
        .iter()
        .map(|(name, value)| format!("{}={}", encode_component(name), encode_component(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Returns the upper-case hex digit of a nibble.
fn hex_digit(nibble: u8) -> char {
    char::from(b"0123456789ABCDEF"[usize::from(nibble)])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asserts the documented encoding of the characters a callback URL uses.
    #[test]
    fn encode_component_leaves_unreserved_bytes_alone() {
        assert_eq!(encode_component("aZ09-_.~"), "aZ09-_.~");
    }

    /// Asserts that reserved characters are escaped byte by byte.
    #[test]
    fn encode_component_escapes_reserved_bytes() {
        assert_eq!(encode_component("a b"), "a%20b");
        assert_eq!(
            encode_component("https://hs.example/cb?state=x&y=1"),
            "https%3A%2F%2Fhs.example%2Fcb%3Fstate%3Dx%26y%3D1"
        );
        assert_eq!(encode_component("Bj\u{f6}rk"), "Bj%C3%B6rk");
    }

    /// Asserts that both names and values are encoded and that order is kept.
    #[test]
    fn query_string_encodes_names_and_values() {
        let params = vec![
            ("method".to_string(), "auth.getSession".to_string()),
            ("token".to_string(), "a b".to_string()),
        ];

        assert_eq!(query_string(&params), "method=auth.getSession&token=a%20b");
    }

    /// Asserts base URL normalization and the HTTP scheme test.
    #[test]
    fn base_urls_are_normalized_and_scheme_checked() {
        assert_eq!(
            normalize_base_url(" https://ws.audioscrobbler.com/2.0/ "),
            "https://ws.audioscrobbler.com/2.0"
        );
        assert!(is_http_url("https://ws.audioscrobbler.com/2.0"));
        assert!(is_http_url("http://127.0.0.1:8080"));
        assert!(!is_http_url("ws.audioscrobbler.com"));
        assert!(!is_http_url("https:///2.0"));
    }
}
