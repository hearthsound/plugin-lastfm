//! Account linking through Last.fm's web authentication page.
//!
//! The listener approves the application on Last.fm, which sends a one-use
//! token to the server's callback URL. The plugin exchanges that token through
//! the signed `auth.getSession` method and stores the resulting session key and
//! user name as the linked account's config.

use hearthsound_plugin::scrobble_discovery_link_provider::exports::hearthsound::plugin::account_link::Account;

use crate::lastfm::Session;

/// Returns the `token` query parameter of a callback.
///
/// # Parameters
///
/// - `query`: every query parameter the server received, in arrival order.
///
/// # Returns
///
/// The first non-empty `token` value, or `None` when the callback carries none.
pub fn token_from_query(query: &[(String, String)]) -> Option<String> {
    query
        .iter()
        .find(|(name, _)| name == "token")
        .map(|(_, value)| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Returns the parameters of the session exchange, before signing.
///
/// # Parameters
///
/// - `token`: the token the callback received.
///
/// # Returns
///
/// `method` and `token`; the client adds its API key and `format`, and signs
/// the whole set.
pub fn session_params(token: &str) -> Vec<(String, String)> {
    vec![
        ("method".to_string(), "auth.getSession".to_string()),
        ("token".to_string(), token.to_string()),
    ]
}

/// Builds the linked account from a web service session.
///
/// # Parameters
///
/// - `session`: the session Last.fm returned.
///
/// # Returns
///
/// The user name to show and the config authenticated calls later read: the
/// session key and the user name as JSON.
pub fn account(session: Session) -> Account {
    let config = serde_json::json!({
        "sessionKey": session.key,
        "userName": session.name,
    });

    Account {
        name: session.name,
        config: config.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signature;
    use crate::url;

    /// Builds query pairs from string literals.
    fn query(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect()
    }

    /// Asserts that the callback token is found and trimmed.
    #[test]
    fn reads_the_callback_token() {
        assert_eq!(
            token_from_query(&query(&[("state", "n1"), ("token", " t1 ")])),
            Some("t1".to_string())
        );
    }

    /// Asserts that a callback without a usable token yields none.
    #[test]
    fn ignores_missing_and_empty_tokens() {
        assert_eq!(token_from_query(&query(&[("state", "n1")])), None);
        assert_eq!(token_from_query(&query(&[("token", " ")])), None);
    }

    /// Asserts that the session exchange signs to the expected digest.
    ///
    /// The expected digest is MD5 of
    /// `api_keyabc123methodauth.getSessiontokenTOKEN123secret`.
    #[test]
    fn signs_the_session_exchange() {
        let mut params = session_params("TOKEN123");
        params.push(("api_key".to_string(), "abc123".to_string()));
        params.push(("format".to_string(), "json".to_string()));

        assert_eq!(
            signature::signature(&params, "secret"),
            "5a659d3cf4647b99d1db9a5fa540822f"
        );
    }

    /// Asserts the stored account name and config.
    #[test]
    fn builds_the_linked_account() {
        let session: crate::lastfm::SessionResponse =
            serde_json::from_str(include_str!("fixtures/session.json")).unwrap();

        let account = account(session.session);

        assert_eq!(account.name, "rj");
        assert_eq!(
            account.config,
            r#"{"sessionKey":"71e2b76c4e68e05c2b6d2e5f0e0e2f1a","userName":"rj"}"#
        );
    }

    /// Asserts the approval URL carries the key and the encoded callback.
    #[test]
    fn builds_the_approval_url() {
        assert_eq!(
            url::auth_url("abc123", "https://hs.example/cb?state=n1"),
            "https://www.last.fm/api/auth/?api_key=abc123&cb=https%3A%2F%2Fhs.example%2Fcb%3Fstate%3Dn1"
        );
    }
}
