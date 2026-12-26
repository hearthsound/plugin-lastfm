//! Last.fm plugin: a Hearthsound provider that scrobbles listening history,
//! suggests music and links a listener's Last.fm account.
//!
//! The plugin implements `lifecycle` (configuration validation and a health
//! probe), `scrobble` (now playing, finished listens and love/unlove feedback),
//! `discovery` (similar tracks and artists, an artist's top tracks and per-user
//! recommendations) and the `account-link` capability, which lets a listener
//! approve this application on Last.fm and store the session key that
//! authenticated calls carry.
//!
//! The instance settings are the application's API key and shared secret, which
//! the administrator obtains from the Last.fm API account page, plus the base
//! URL of the web service. The listener's account is linked through Last.fm's
//! web authentication page, so the plugin declares no user config schema.
//!
//! The pure logic sits in private modules: request signing in [`signature`],
//! URL and body encoding in [`url`], parameter construction in [`scrobble`],
//! response decoding in [`lastfm`], record mapping in [`map`] and
//! recommendation planning in [`discovery`]. The binding-coupled glue that
//! drives it - the HTTP client and the provider interfaces - stays in [`api`]
//! and this module.
//!
//! # Tests
//!
//! The pure logic is unit-tested on the host target against offline fixtures:
//!
//! ```text
//! cargo test
//! ```
//!
//! Rustdoc examples are `text` blocks rather than doctests, because the crate is
//! a `cdylib` for `wasm32-wasip2` and has no host library target for a doctest
//! to link against. Every example appears as an assertion in the unit tests of
//! the module that carries it.

#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

use hearthsound_plugin::scrobble_discovery_link_provider::exports::hearthsound::plugin::account_link::{
    Account, Guest as AccountLinkGuest, LinkMethod,
};
use hearthsound_plugin::scrobble_discovery_link_provider::exports::hearthsound::plugin::discovery::{
    ArtistSeed, GeneratedPlaylist, Guest as DiscoveryGuest, SuggestedArtist, SuggestedTrack,
    TrackSeed,
};
use hearthsound_plugin::scrobble_discovery_link_provider::exports::hearthsound::plugin::lifecycle::Guest as LifecycleGuest;
use hearthsound_plugin::scrobble_discovery_link_provider::exports::hearthsound::plugin::scrobble::{
    FeedbackValue, Guest as ScrobbleGuest, Listen, ScrobbleLimits,
};
use hearthsound_plugin::types::{ProviderError, UserContext};

mod api;
mod discovery;
mod lastfm;
mod link;
mod map;
mod scrobble;
mod signature;
mod url;

/// The plugin implementation.
struct Lastfm;

/// Server-scoped configuration of the plugin.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Config {
    /// The application's Last.fm API key.
    #[serde(default)]
    api_key: String,
    /// The application's shared secret, used to sign authenticated calls.
    #[serde(default)]
    api_secret: String,
    /// Base URL of the Last.fm web service.
    #[serde(default = "default_base_url")]
    base_url: String,
}

/// Returns the base URL used when the instance configuration omits one.
fn default_base_url() -> String {
    url::DEFAULT_BASE_URL.to_string()
}

/// Checks a parsed configuration and returns every problem it has.
///
/// # Parameters
///
/// - `config`: the parsed server-scoped configuration.
///
/// # Returns
///
/// One message per problem; empty when the configuration is usable.
fn check_config(config: &Config) -> Vec<String> {
    let mut errors = Vec::new();

    if config.api_key.trim().is_empty() {
        errors.push("apiKey is required".to_string());
    }
    if config.api_secret.trim().is_empty() {
        errors.push("apiSecret is required".to_string());
    }
    if !url::is_http_url(&url::normalize_base_url(&config.base_url)) {
        errors.push(format!(
            "baseUrl must be an http or https URL, got `{}`",
            config.base_url
        ));
    }

    errors
}

/// Builds a Last.fm client from the instance's server-scoped configuration.
///
/// # Errors
///
/// Returns [`ProviderError::InvalidConfig`] when the configuration cannot be
/// read or is unusable.
fn client() -> Result<api::Client, ProviderError> {
    let config: Config = hearthsound_plugin::config::server_config()?;
    api::Client::new(&config.base_url, &config.api_key, &config.api_secret)
}

/// Implements the lifecycle interface.
impl LifecycleGuest for Lastfm {
    fn validate_config(server_config: String) -> Result<(), Vec<String>> {
        let config: Config = match serde_json::from_str(&server_config) {
            Ok(config) => config,
            Err(error) => return Err(vec![format!("server config: {error}")]),
        };
        let errors = check_config(&config);

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn health() -> Result<String, ProviderError> {
        let client = client()?;
        client.token()?;

        Ok(format!("Last.fm API reachable at {}", client.base_url))
    }
}

/// Implements the scrobble interface.
impl ScrobbleGuest for Lastfm {
    fn get_limits() -> ScrobbleLimits {
        ScrobbleLimits {
            max_batch: scrobble::MAX_BATCH,
            min_interval_ms: scrobble::MIN_INTERVAL_MS,
            feedback: true,
        }
    }

    fn now_playing(user: UserContext, track: Listen) -> Result<(), ProviderError> {
        let credentials = scrobble::credentials(user.config.as_deref())?;

        client()?.now_playing(&credentials.session_key, &track)
    }

    fn submit_listens(user: UserContext, listens: Vec<Listen>) -> Result<(), ProviderError> {
        let credentials = scrobble::credentials(user.config.as_deref())?;

        client()?.scrobble(&credentials.session_key, &listens)
    }

    fn send_feedback(
        user: UserContext,
        track: Listen,
        value: FeedbackValue,
    ) -> Result<(), ProviderError> {
        let credentials = scrobble::credentials(user.config.as_deref())?;

        client()?.feedback(&credentials.session_key, &track, value)
    }
}

/// Implements the discovery interface.
impl DiscoveryGuest for Lastfm {
    fn similar_tracks(
        _user: Option<UserContext>,
        seed: TrackSeed,
        limit: u32,
    ) -> Result<Vec<SuggestedTrack>, ProviderError> {
        client()?.similar_tracks(&seed, limit)
    }

    fn similar_artists(
        _user: Option<UserContext>,
        seed: ArtistSeed,
        limit: u32,
    ) -> Result<Vec<SuggestedArtist>, ProviderError> {
        client()?.similar_artists(&seed, limit)
    }

    fn artist_top_tracks(
        _user: Option<UserContext>,
        seed: ArtistSeed,
        limit: u32,
    ) -> Result<Vec<SuggestedTrack>, ProviderError> {
        client()?.top_tracks(&seed, limit)
    }

    fn genre_top_tracks(
        _user: Option<UserContext>,
        genre: String,
        limit: u32,
    ) -> Result<Vec<SuggestedTrack>, ProviderError> {
        client()?.tag_top_tracks(&genre, limit)
    }

    fn genre_top_artists(
        _user: Option<UserContext>,
        genre: String,
        limit: u32,
    ) -> Result<Vec<SuggestedArtist>, ProviderError> {
        client()?.tag_top_artists(&genre, limit)
    }

    fn recommended_tracks(
        user: UserContext,
        limit: u32,
    ) -> Result<Vec<SuggestedTrack>, ProviderError> {
        let credentials = scrobble::credentials(user.config.as_deref())?;

        if credentials.user_name.trim().is_empty() {
            return Err(ProviderError::InvalidConfig(
                "stored Last.fm account has no user name".to_string(),
            ));
        }

        discovery::recommended(&client()?, &credentials.user_name, limit)
    }

    fn playlists(_user: UserContext) -> Result<Vec<GeneratedPlaylist>, ProviderError> {
        Ok(Vec::new())
    }
}

/// Implements the account-link capability.
impl AccountLinkGuest for Lastfm {
    fn get_link_method() -> LinkMethod {
        LinkMethod::Browser
    }

    fn verify_account(_user: UserContext) -> Result<Account, ProviderError> {
        Err(ProviderError::InvalidConfig(
            "Last.fm accounts link through the browser".to_string(),
        ))
    }

    fn begin_link(_user: UserContext, callback_url: String) -> Result<String, ProviderError> {
        let client = client()?;

        Ok(url::auth_url(&client.api_key, &callback_url))
    }

    fn complete_link(
        _user: UserContext,
        query: Vec<(String, String)>,
    ) -> Result<Account, ProviderError> {
        let token = link::token_from_query(&query).ok_or_else(|| {
            ProviderError::InvalidConfig("the Last.fm callback carried no token".to_string())
        })?;
        let session = client()?.session(&token)?;

        Ok(link::account(session))
    }
}

hearthsound_plugin::export_scrobble_discovery_link_provider!(Lastfm);

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a configuration JSON document for the tests.
    fn config(api_key: &str, api_secret: &str, base_url: &str) -> String {
        serde_json::json!({
            "apiKey": api_key,
            "apiSecret": api_secret,
            "baseUrl": base_url,
        })
        .to_string()
    }

    /// Asserts that a complete configuration passes validation.
    #[test]
    fn accepts_a_complete_configuration() {
        assert_eq!(
            Lastfm::validate_config(config(
                "key",
                "secret",
                "https://ws.audioscrobbler.com/2.0/"
            )),
            Ok(())
        );
    }

    /// Asserts that defaults fill the base URL.
    #[test]
    fn accepts_a_configuration_without_a_base_url() {
        assert_eq!(
            Lastfm::validate_config(r#"{"apiKey":"key","apiSecret":"secret"}"#.to_string()),
            Ok(())
        );
    }

    /// Asserts that each missing credential is reported.
    #[test]
    fn reports_missing_credentials() {
        let errors = Lastfm::validate_config(config(" ", "", "https://ws.audioscrobbler.com/2.0/"))
            .unwrap_err();

        assert_eq!(errors.len(), 2);
        assert!(errors.iter().any(|error| error.contains("apiKey")));
        assert!(errors.iter().any(|error| error.contains("apiSecret")));
    }

    /// Asserts that a base URL without a scheme is refused.
    #[test]
    fn reports_a_base_url_without_a_scheme() {
        let errors =
            Lastfm::validate_config(config("key", "secret", "ws.audioscrobbler.com")).unwrap_err();

        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("baseUrl"), "{}", errors[0]);
    }

    /// Asserts that malformed configuration is refused with a message.
    #[test]
    fn reports_malformed_configuration() {
        let errors = Lastfm::validate_config("not json".to_string()).unwrap_err();

        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("server config"), "{}", errors[0]);
    }

    /// Asserts that the account-link capability reports the browser method.
    #[test]
    fn links_through_the_browser() {
        assert_eq!(Lastfm::get_link_method(), LinkMethod::Browser);
    }

    /// Asserts the message a config-method link attempt receives.
    #[test]
    fn refuses_to_verify_a_user_config() {
        let user = UserContext {
            user_id: "user".to_string(),
            config: None,
        };

        assert!(matches!(
            Lastfm::verify_account(user),
            Err(ProviderError::InvalidConfig(message))
                if message == "Last.fm accounts link through the browser"
        ));
    }
}
