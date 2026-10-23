//! Serde types for the Last.fm web service responses.

use serde::Deserialize;

/// Response of `auth.getSession`.
#[derive(Debug, Deserialize)]
pub struct SessionResponse {
    /// The web service session.
    pub session: Session,
}

/// A Last.fm web service session.
#[derive(Debug, Deserialize)]
pub struct Session {
    /// The listener's user name.
    pub name: String,
    /// The session key authenticated calls carry as `sk`.
    pub key: String,
}

/// Response of `auth.getToken`.
#[derive(Debug, Deserialize)]
pub struct TokenResponse {
    /// A request token, valid for one authorisation and 60 minutes.
    #[serde(default)]
    pub token: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asserts that a session response decodes the name and the key.
    #[test]
    fn decodes_a_session() {
        let response: SessionResponse =
            serde_json::from_str(include_str!("fixtures/session.json")).unwrap();

        assert_eq!(response.session.name, "rj");
        assert_eq!(response.session.key, "71e2b76c4e68e05c2b6d2e5f0e0e2f1a");
    }
}
