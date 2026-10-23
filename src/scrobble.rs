//! The scrobble interface: now playing, finished listens and love/unlove.
//!
//! Last.fm takes authenticated calls as form posts signed with the
//! application's shared secret. A batch of listens is one `track.scrobble`
//! call carrying parallel `artist[i]`, `track[i]` and `timestamp[i]` arrays;
//! the web service accepts at most 50 listens per call, which is also the batch
//! size this plugin advertises to the server.

use hearthsound_plugin::scrobble_discovery_link_provider::exports::hearthsound::plugin::scrobble::{
    FeedbackValue, Listen,
};
use hearthsound_plugin::types::ProviderError;
use serde::Deserialize;

/// Most listens one `track.scrobble` call may carry.
pub const MAX_BATCH: u32 = 50;

/// Least time between two calls to Last.fm, enforced by the server.
pub const MIN_INTERVAL_MS: u32 = 200;

/// The stored credentials of a linked Last.fm account.
#[derive(Debug)]
pub struct Credentials {
    /// The web service session key, sent as `sk`.
    pub session_key: String,
    /// The listener's Last.fm user name.
    pub user_name: String,
}

/// The config a linked account stores.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionConfig {
    /// The web service session key.
    session_key: String,
    /// The listener's Last.fm user name.
    #[serde(default)]
    user_name: String,
}

/// Reads the session key out of a user's stored provider config.
///
/// # Parameters
///
/// - `config`: the JSON object the account-link flow stored, or `None` when the
///   user has not linked an account.
///
/// # Returns
///
/// The credentials authenticated calls carry.
///
/// # Errors
///
/// Returns [`ProviderError::InvalidConfig`] when the user has not linked an
/// account, when the stored config is not JSON of the expected shape, and when
/// the session key is empty.
pub fn credentials(config: Option<&str>) -> Result<Credentials, ProviderError> {
    let Some(config) = config else {
        return Err(ProviderError::InvalidConfig(
            "this Last.fm account is not linked".to_string(),
        ));
    };
    let stored: SessionConfig = serde_json::from_str(config).map_err(|error| {
        ProviderError::InvalidConfig(format!("stored Last.fm account: {error}"))
    })?;

    if stored.session_key.trim().is_empty() {
        return Err(ProviderError::InvalidConfig(
            "stored Last.fm account has an empty session key".to_string(),
        ));
    }

    Ok(Credentials {
        session_key: stored.session_key,
        user_name: stored.user_name,
    })
}

/// Builds the artist and track parameters every scrobble call shares.
///
/// # Parameters
///
/// - `listen`: the track to report.
///
/// # Returns
///
/// `artist` (the primary credit) and `track`, in that order.
pub fn track_params(listen: &Listen) -> Vec<(String, String)> {
    vec![
        ("artist".to_string(), primary_artist(listen)),
        ("track".to_string(), listen.title.clone()),
    ]
}

/// Builds the parameters of one `track.updateNowPlaying` call.
///
/// # Parameters
///
/// - `listen`: the track that started playing.
///
/// # Returns
///
/// The artist and title, plus the album, length in whole seconds and track
/// number when the server knows them.
pub fn now_playing_params(listen: &Listen) -> Vec<(String, String)> {
    let mut params = track_params(listen);

    if let Some(album) = &listen.album {
        params.push(("album".to_string(), album.clone()));
    }
    if let Some(seconds) = duration_seconds(listen) {
        params.push(("duration".to_string(), seconds));
    }
    if let Some(number) = listen.track_number {
        params.push(("trackNumber".to_string(), number.to_string()));
    }

    params
}

/// Builds the indexed parameters of one `track.scrobble` call.
///
/// # Parameters
///
/// - `listens`: the listens one call reports; at most [`MAX_BATCH`].
///
/// # Returns
///
/// `artist[i]`, `track[i]`, `timestamp[i]` for every listen, plus `album[i]`
/// and `trackNumber[i]` when known, in listen order. The timestamp is the start
/// of playback in whole seconds.
pub fn scrobble_params(listens: &[Listen]) -> Vec<(String, String)> {
    let mut params = Vec::with_capacity(listens.len() * 5);

    for (index, listen) in listens.iter().enumerate() {
        params.push((format!("artist[{index}]"), primary_artist(listen)));
        params.push((format!("track[{index}]"), listen.title.clone()));
        params.push((
            format!("timestamp[{index}]"),
            (listen.listened_at / 1000).to_string(),
        ));
        if let Some(album) = &listen.album {
            params.push((format!("album[{index}]"), album.clone()));
        }
        if let Some(number) = listen.track_number {
            params.push((format!("trackNumber[{index}]"), number.to_string()));
        }
    }

    params
}

/// Splits listens into batches of the size Last.fm accepts.
///
/// # Parameters
///
/// - `listens`: the listens to deliver.
///
/// # Returns
///
/// Slices of at most [`MAX_BATCH`] listens, in order; empty input yields no
/// batches.
pub fn batches(listens: &[Listen]) -> Vec<&[Listen]> {
    listens.chunks(MAX_BATCH as usize).collect()
}

/// Returns the `track.love` or `track.unlove` method for a feedback value.
///
/// # Parameters
///
/// - `value`: the listener's opinion.
///
/// # Returns
///
/// `track.love` for a love, and `track.unlove` for a hate or for clearing a
/// previous opinion, because Last.fm has no separate dislike state.
pub fn feedback_method(value: FeedbackValue) -> &'static str {
    match value {
        FeedbackValue::Love => "track.love",
        FeedbackValue::Hate | FeedbackValue::Clear => "track.unlove",
    }
}

/// Returns the primary artist of a listen.
fn primary_artist(listen: &Listen) -> String {
    listen.artists.first().cloned().unwrap_or_default()
}

/// Returns a listen's length in whole seconds, when it is known and non-zero.
fn duration_seconds(listen: &Listen) -> Option<String> {
    let milliseconds = listen.duration_ms?;

    if milliseconds == 0 {
        return None;
    }

    Some((u64::from(milliseconds) / 1000).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a listen for the tests.
    fn listen(
        title: &str,
        artist: &str,
        album: Option<&str>,
        duration_ms: Option<u32>,
        track_number: Option<u16>,
        listened_at: u64,
    ) -> Listen {
        Listen {
            title: title.to_string(),
            artists: vec![artist.to_string()],
            album: album.map(str::to_string),
            album_artist: None,
            duration_ms,
            track_number,
            ids: Vec::new(),
            listened_at,
            client: None,
        }
    }

    /// Asserts the advertised pacing and batching.
    #[test]
    fn advertises_the_last_fm_limits() {
        assert_eq!(MAX_BATCH, 50);
        assert_eq!(MIN_INTERVAL_MS, 200);
    }

    /// Asserts that the now-playing call carries the optional fields.
    #[test]
    fn builds_now_playing_parameters() {
        let one = listen(
            "Everything In Its Right Place",
            "Radiohead",
            Some("Kid A"),
            Some(240_500),
            Some(1),
            1_700_000_000_000,
        );

        assert_eq!(
            now_playing_params(&one),
            vec![
                ("artist".to_string(), "Radiohead".to_string()),
                (
                    "track".to_string(),
                    "Everything In Its Right Place".to_string()
                ),
                ("album".to_string(), "Kid A".to_string()),
                ("duration".to_string(), "240".to_string()),
                ("trackNumber".to_string(), "1".to_string()),
            ]
        );
    }

    /// Asserts that a scrobble call numbers its arrays per listen.
    #[test]
    fn builds_indexed_scrobble_parameters() {
        let listens = [
            listen("A", "One", Some("First"), None, None, 1_700_000_000_999),
            listen("B", "Two", None, Some(90_000), Some(4), 1_700_000_100_000),
        ];

        assert_eq!(
            scrobble_params(&listens),
            vec![
                ("artist[0]".to_string(), "One".to_string()),
                ("track[0]".to_string(), "A".to_string()),
                ("timestamp[0]".to_string(), "1700000000".to_string()),
                ("album[0]".to_string(), "First".to_string()),
                ("artist[1]".to_string(), "Two".to_string()),
                ("track[1]".to_string(), "B".to_string()),
                ("timestamp[1]".to_string(), "1700000100".to_string()),
                ("trackNumber[1]".to_string(), "4".to_string()),
            ]
        );
    }

    /// Asserts that more than 50 listens become several calls.
    #[test]
    fn splits_listens_into_batches() {
        let listens = vec![listen("A", "One", None, None, None, 0); 120];
        let batches = batches(&listens);

        assert_eq!(batches.len(), 3);
        assert_eq!(batches[0].len(), 50);
        assert_eq!(batches[1].len(), 50);
        assert_eq!(batches[2].len(), 20);
    }

    /// Asserts that an empty delivery produces no call.
    #[test]
    fn an_empty_delivery_has_no_batches() {
        assert!(batches(&[]).is_empty());
    }

    /// Asserts the love/unlove mapping.
    #[test]
    fn maps_feedback_to_love_or_unlove() {
        assert_eq!(feedback_method(FeedbackValue::Love), "track.love");
        assert_eq!(feedback_method(FeedbackValue::Hate), "track.unlove");
        assert_eq!(feedback_method(FeedbackValue::Clear), "track.unlove");
    }

    /// Asserts that a stored browser-link config yields its session key.
    #[test]
    fn reads_a_linked_account() {
        let credentials = credentials(Some(
            r#"{"sessionKey":"71e2b76c4e68e05c2b6d2e5f0e0e2f1a","userName":"rj"}"#,
        ))
        .unwrap();

        assert_eq!(credentials.session_key, "71e2b76c4e68e05c2b6d2e5f0e0e2f1a");
        assert_eq!(credentials.user_name, "rj");
    }

    /// Asserts that missing, malformed and empty account configs are refused.
    #[test]
    fn refuses_an_unusable_account_config() {
        assert!(matches!(
            credentials(None),
            Err(ProviderError::InvalidConfig(message)) if message.contains("not linked")
        ));
        assert!(matches!(
            credentials(Some("{}")),
            Err(ProviderError::InvalidConfig(_))
        ));
        assert!(matches!(
            credentials(Some("not json")),
            Err(ProviderError::InvalidConfig(_))
        ));
        assert!(matches!(
            credentials(Some(r#"{"sessionKey":""}"#)),
            Err(ProviderError::InvalidConfig(_))
        ));
    }
}
