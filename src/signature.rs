//! Request signing for the Last.fm web service.
//!
//! Last.fm signs an authenticated call by sorting its parameters by name,
//! concatenating each `<name><value>` pair, appending the application's shared
//! secret and hashing the result with MD5. The `format` and `callback`
//! parameters are never part of the signature, and the signature itself is sent
//! as `api_sig`.

use md5::{Digest, Md5};

/// Parameters that are excluded from a signature.
const UNSIGNED: [&str; 2] = ["format", "callback"];

/// Computes the signature of one call.
///
/// # Parameters
///
/// - `params`: the parameters of the call, in any order; `format`, `callback`
///   and a previous `api_sig` are ignored.
/// - `secret`: the application's shared secret.
///
/// # Returns
///
/// The lower-case hex MD5 digest of the sorted `<name><value>` pairs followed
/// by the secret.
///
/// # Example
///
/// ```text
/// signature(
///     &[
///         ("api_key".to_string(), "xxxxxxxxxx".to_string()),
///         ("method".to_string(), "auth.getSession".to_string()),
///         ("token".to_string(), "yyyyyy".to_string()),
///     ],
///     "ilovecher",
/// ) == "b87d61da3cda91a8b6746c4aef55d6f8"
/// ```
pub fn signature(params: &[(String, String)], secret: &str) -> String {
    let mut signed: Vec<(&str, &str)> = params
        .iter()
        .filter(|(name, _)| name != "api_sig" && !UNSIGNED.iter().any(|unsigned| name == unsigned))
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    signed.sort_by(|left, right| left.0.cmp(right.0));

    let mut hasher = Md5::new();
    for (name, value) in signed {
        hasher.update(name.as_bytes());
        hasher.update(value.as_bytes());
    }
    hasher.update(secret.as_bytes());

    hex(&hasher.finalize())
}

/// Appends the signature of `params` to the list.
///
/// # Parameters
///
/// - `params`: the parameters of the call; the signature is pushed as `api_sig`.
/// - `secret`: the application's shared secret.
pub fn sign(params: &mut Vec<(String, String)>, secret: &str) {
    let value = signature(params, secret);
    params.push(("api_sig".to_string(), value));
}

/// Encodes bytes as lower-case hex.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds owned parameter pairs from string literals.
    fn params(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect()
    }

    /// Asserts the worked example of the Last.fm authentication specification.
    #[test]
    fn matches_the_documented_signature_example() {
        let call = params(&[
            ("api_key", "xxxxxxxxxx"),
            ("method", "auth.getSession"),
            ("token", "yyyyyy"),
        ]);

        assert_eq!(
            signature(&call, "ilovecher"),
            "b87d61da3cda91a8b6746c4aef55d6f8"
        );
    }

    /// Asserts that parameter order does not change the signature.
    #[test]
    fn sorts_parameters_by_name() {
        let sorted = params(&[
            ("api_key", "xxxxxxxxxx"),
            ("method", "auth.getSession"),
            ("token", "yyyyyy"),
        ]);
        let shuffled = params(&[
            ("token", "yyyyyy"),
            ("api_key", "xxxxxxxxxx"),
            ("method", "auth.getSession"),
        ]);

        assert_eq!(
            signature(&sorted, "ilovecher"),
            signature(&shuffled, "ilovecher")
        );
    }

    /// Asserts the two parameters the specification excludes.
    #[test]
    fn excludes_format_and_callback() {
        let bare = params(&[
            ("api_key", "xxxxxxxxxx"),
            ("method", "auth.getSession"),
            ("token", "yyyyyy"),
        ]);
        let decorated = params(&[
            ("api_key", "xxxxxxxxxx"),
            ("format", "json"),
            ("callback", "https://hs.example/cb"),
            ("method", "auth.getSession"),
            ("token", "yyyyyy"),
        ]);

        assert_eq!(
            signature(&bare, "ilovecher"),
            signature(&decorated, "ilovecher")
        );
    }

    /// Asserts that `sign` appends the computed value under `api_sig`.
    #[test]
    fn sign_appends_the_signature() {
        let mut call = params(&[
            ("api_key", "xxxxxxxxxx"),
            ("method", "auth.getSession"),
            ("token", "yyyyyy"),
        ]);
        sign(&mut call, "ilovecher");

        assert_eq!(
            call.last(),
            Some(&(
                "api_sig".to_string(),
                "b87d61da3cda91a8b6746c4aef55d6f8".to_string()
            ))
        );
    }
}
