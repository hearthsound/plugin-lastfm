//! Serde types for the Last.fm web service responses.

use serde::Deserialize;

/// Response of `auth.getToken`.
#[derive(Debug, Deserialize)]
pub struct TokenResponse {
    /// A request token, valid for one authorisation and 60 minutes.
    #[serde(default)]
    pub token: String,
}
