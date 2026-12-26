//! HTTP access to the Last.fm web service through the `host-http` import.
//!
//! This is the only module that touches the network. Public methods are plain
//! GET requests carrying the API key; authenticated methods are signed form
//! posts carrying the session key. The response body is inspected before it is
//! believed, because Last.fm reports most failures as an `error` member of a
//! JSON body rather than as an HTTP error status.

use hearthsound_plugin::host::http;
use hearthsound_plugin::http as client;
use hearthsound_plugin::scrobble_discovery_link_provider::exports::hearthsound::plugin::discovery::{
    ArtistSeed, SuggestedArtist, SuggestedTrack, TrackSeed,
};
use hearthsound_plugin::scrobble_discovery_link_provider::exports::hearthsound::plugin::scrobble::{
    FeedbackValue, Listen,
};
use hearthsound_plugin::types::ProviderError;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde::Deserializer;
use serde_json::Value;

use crate::lastfm::{
    Session, SessionResponse, SimilarArtistsResponse, SimilarTracksResponse, TagTopTracksResponse,
    TokenResponse, TopArtistsResponse, TopTracksResponse,
};
use crate::map;
use crate::scrobble;
use crate::signature;
use crate::url;

/// Wall-clock budget for one Last.fm request, in milliseconds.
///
/// The host clamps this to its own ceiling and to the remaining call deadline.
const REQUEST_TIMEOUT_MS: u32 = 10_000;

/// Most entries one discovery listing asks Last.fm for.
const MAX_LISTING_LIMIT: u32 = 100;

/// Delay reported when Last.fm answers with its rate limit error.
const RATE_LIMIT_RETRY_MS: u32 = 1_000;

/// Number of characters of a response body kept in an error message.
const ERROR_BODY_CHARS: usize = 500;

/// A configured client for the Last.fm web service.
#[derive(Debug, Clone)]
pub struct Client {
    /// Base URL of the web service, without a trailing slash.
    pub base_url: String,
    /// The application's API key.
    pub api_key: String,
    /// The application's shared secret.
    api_secret: String,
}

impl Client {
    /// Builds a client from the instance's server-scoped configuration.
    ///
    /// # Parameters
    ///
    /// - `base_url`: the configured web service URL.
    /// - `api_key`: the application's API key.
    /// - `api_secret`: the application's shared secret.
    ///
    /// # Returns
    ///
    /// A client whose base URL is trimmed and whose credentials are non-empty.
    ///
    /// # Errors
    ///
    /// Returns [`ProviderError::InvalidConfig`] when the base URL is not an
    /// absolute `http` or `https` URL, and when the key or the secret is empty.
    pub fn new(base_url: &str, api_key: &str, api_secret: &str) -> Result<Self, ProviderError> {
        let base_url = url::normalize_base_url(base_url);

        if !url::is_http_url(&base_url) {
            return Err(ProviderError::InvalidConfig(format!(
                "baseUrl must be an http or https URL, got `{base_url}`"
            )));
        }
        if api_key.trim().is_empty() {
            return Err(ProviderError::InvalidConfig(
                "the Last.fm API key is not configured".to_string(),
            ));
        }
        if api_secret.trim().is_empty() {
            return Err(ProviderError::InvalidConfig(
                "the Last.fm API secret is not configured".to_string(),
            ));
        }

        Ok(Self {
            base_url,
            api_key: api_key.to_string(),
            api_secret: api_secret.to_string(),
        })
    }

    /// Requests a request token, which checks that the credentials work.
    ///
    /// # Returns
    ///
    /// The token Last.fm issued.
    ///
    /// # Errors
    ///
    /// Returns the provider error of a refused or failed call, and
    /// [`ProviderError::Internal`] when the response carries no token.
    pub fn token(&self) -> Result<String, ProviderError> {
        let response: TokenResponse =
            self.get(vec![("method".to_string(), "auth.getToken".to_string())])?;

        if response.token.is_empty() {
            return Err(ProviderError::Internal(
                "auth.getToken returned no token".to_string(),
            ));
        }

        Ok(response.token)
    }

    /// Creates a web service session from an authorised request token.
    ///
    /// # Parameters
    ///
    /// - `token`: the token Last.fm sent to the callback URL.
    ///
    /// # Returns
    ///
    /// The session, holding the listener's name and key.
    ///
    /// # Errors
    ///
    /// Returns [`ProviderError::Unauthorized`] when Last.fm refuses the token,
    /// and the transport or decoding error of a failed call.
    pub fn session(&self, token: &str) -> Result<Session, ProviderError> {
        let response: SessionResponse = self.signed(crate::link::session_params(token))?;

        Ok(response.session)
    }

    /// Reports that a track started playing.
    ///
    /// # Parameters
    ///
    /// - `session_key`: the linked account's session key.
    /// - `listen`: the track that started.
    ///
    /// # Errors
    ///
    /// Returns the provider error of a failed call.
    pub fn now_playing(&self, session_key: &str, listen: &Listen) -> Result<(), ProviderError> {
        let mut params = vec![
            ("method".to_string(), "track.updateNowPlaying".to_string()),
            ("sk".to_string(), session_key.to_string()),
        ];
        params.extend(scrobble::now_playing_params(listen));
        self.signed::<Value>(params).map(|_| ())
    }

    /// Reports finished listens.
    ///
    /// Last.fm answers a `track.scrobble` call with the scrobbles it accepted
    /// and the scrobbles it ignored, so a successful answer is not the same as
    /// a delivered listen. Ignored listens are not a delivery: the call fails
    /// with [`ProviderError::NotFound`], and the server re-sends the batch row
    /// by row, which parks only the listens Last.fm refused. The ignored codes
    /// are written to the plugin log, because the shared error type carries no
    /// free-form message for this variant.
    ///
    /// # Parameters
    ///
    /// - `session_key`: the linked account's session key.
    /// - `listens`: the listens to report; more than [`scrobble::MAX_BATCH`]
    ///   becomes several calls.
    ///
    /// # Errors
    ///
    /// Returns the provider error of the first failed call - including a call
    /// that Last.fm answered while ignoring at least one listen - and the
    /// listens of later batches are then not sent.
    pub fn scrobble(&self, session_key: &str, listens: &[Listen]) -> Result<(), ProviderError> {
        for batch in scrobble::batches(listens) {
            let mut params = vec![
                ("method".to_string(), "track.scrobble".to_string()),
                ("sk".to_string(), session_key.to_string()),
            ];
            params.extend(scrobble::scrobble_params(batch));
            let response: ScrobbleResponse = self.signed(params)?;
            if let Err(error) = check_scrobbles(&response) {
                let attr = &response.scrobbles.attr;
                hearthsound_plugin::warn!(
                    "Last.fm ignored part of a listen batch: ignored={}, accepted={}, codes={:?}",
                    attr.ignored,
                    attr.accepted,
                    ignore_codes(&response)
                );
                return Err(error);
            }
        }

        Ok(())
    }

    /// Sends the listener's opinion of a track.
    ///
    /// # Parameters
    ///
    /// - `session_key`: the linked account's session key.
    /// - `listen`: the track the opinion is about.
    /// - `value`: the opinion; a hate and a clear both remove the love, because
    ///   Last.fm has no dislike state.
    ///
    /// # Errors
    ///
    /// Returns the provider error of a failed call.
    pub fn feedback(
        &self,
        session_key: &str,
        listen: &Listen,
        value: FeedbackValue,
    ) -> Result<(), ProviderError> {
        let mut params = vec![
            (
                "method".to_string(),
                scrobble::feedback_method(value).to_string(),
            ),
            ("sk".to_string(), session_key.to_string()),
        ];
        params.extend(scrobble::track_params(listen));
        self.signed::<Value>(params).map(|_| ())
    }

    /// Fetches tracks similar to a seed.
    ///
    /// # Parameters
    ///
    /// - `seed`: the seed track; its primary artist and stripped title are used.
    /// - `limit`: most entries to ask for.
    ///
    /// # Returns
    ///
    /// The similar tracks, in the service's order; empty when the seed names no
    /// artist, the limit is zero, or Last.fm knows no such track.
    ///
    /// # Errors
    ///
    /// Returns the provider error of a failed call.
    pub fn similar_tracks(
        &self,
        seed: &TrackSeed,
        limit: u32,
    ) -> Result<Vec<SuggestedTrack>, ProviderError> {
        if seed.artists.is_empty() {
            return Ok(Vec::new());
        }
        if limit == 0 {
            return Ok(Vec::new());
        }

        let response: SimilarTracksResponse = match self.get(similar_tracks_params(seed, limit)) {
            Ok(response) => response,
            Err(ProviderError::NotFound) => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };

        Ok(response
            .similartracks
            .track
            .iter()
            .map(map::suggested_track)
            .collect())
    }

    /// Fetches artists similar to a seed.
    ///
    /// # Parameters
    ///
    /// - `seed`: the seed artist.
    /// - `limit`: most entries to ask for.
    ///
    /// # Returns
    ///
    /// The similar artists, in the service's order; empty when the limit is
    /// zero.
    ///
    /// # Errors
    ///
    /// Returns the provider error of a failed call.
    pub fn similar_artists(
        &self,
        seed: &ArtistSeed,
        limit: u32,
    ) -> Result<Vec<SuggestedArtist>, ProviderError> {
        if limit == 0 {
            return Ok(Vec::new());
        }

        let response: SimilarArtistsResponse = self.get(vec![
            ("method".to_string(), "artist.getSimilar".to_string()),
            ("artist".to_string(), seed.name.clone()),
            ("limit".to_string(), listing_limit(limit).to_string()),
            ("autocorrect".to_string(), "1".to_string()),
        ])?;

        Ok(response
            .similarartists
            .artist
            .iter()
            .map(map::suggested_artist)
            .collect())
    }

    /// Fetches an artist's most played tracks.
    ///
    /// # Parameters
    ///
    /// - `seed`: the artist.
    /// - `limit`: most entries to ask for.
    ///
    /// # Returns
    ///
    /// The tracks, in the service's order; empty when the limit is zero.
    ///
    /// # Errors
    ///
    /// Returns the provider error of a failed call.
    pub fn top_tracks(
        &self,
        seed: &ArtistSeed,
        limit: u32,
    ) -> Result<Vec<SuggestedTrack>, ProviderError> {
        if limit == 0 {
            return Ok(Vec::new());
        }

        let response: TopTracksResponse = self.get(vec![
            ("method".to_string(), "artist.getTopTracks".to_string()),
            ("artist".to_string(), seed.name.clone()),
            ("limit".to_string(), listing_limit(limit).to_string()),
            ("autocorrect".to_string(), "1".to_string()),
        ])?;

        Ok(response
            .toptracks
            .track
            .iter()
            .map(map::suggested_track)
            .collect())
    }

    /// Fetches the tracks most played for a genre or tag.
    ///
    /// # Parameters
    ///
    /// - `genre`: the lowercase genre or tag name.
    /// - `limit`: most entries to ask for.
    ///
    /// # Returns
    ///
    /// The tracks, in the service's order; empty when the limit is zero.
    ///
    /// # Errors
    ///
    /// Returns the provider error of a failed call.
    pub fn tag_top_tracks(
        &self,
        genre: &str,
        limit: u32,
    ) -> Result<Vec<SuggestedTrack>, ProviderError> {
        if limit == 0 {
            return Ok(Vec::new());
        }

        let response: TagTopTracksResponse = self.get(vec![
            ("method".to_string(), "tag.getTopTracks".to_string()),
            ("tag".to_string(), genre.to_string()),
            ("limit".to_string(), listing_limit(limit).to_string()),
        ])?;

        Ok(response
            .tracks
            .track
            .iter()
            .map(map::suggested_track)
            .collect())
    }

    /// Fetches the artists most played for a genre or tag.
    ///
    /// # Parameters
    ///
    /// - `genre`: the lowercase genre or tag name.
    /// - `limit`: most entries to ask for.
    ///
    /// # Returns
    ///
    /// The artists, in the service's order; empty when the limit is zero.
    ///
    /// # Errors
    ///
    /// Returns the provider error of a failed call.
    pub fn tag_top_artists(
        &self,
        genre: &str,
        limit: u32,
    ) -> Result<Vec<SuggestedArtist>, ProviderError> {
        if limit == 0 {
            return Ok(Vec::new());
        }

        let response: TopArtistsResponse = self.get(vec![
            ("method".to_string(), "tag.getTopArtists".to_string()),
            ("tag".to_string(), genre.to_string()),
            ("limit".to_string(), listing_limit(limit).to_string()),
        ])?;

        Ok(response
            .topartists
            .artist
            .iter()
            .map(map::suggested_artist)
            .collect())
    }

    /// Fetches the listener's most played artists of the last month.
    ///
    /// # Parameters
    ///
    /// - `user_name`: the linked account's user name.
    /// - `limit`: most entries to ask for.
    ///
    /// # Returns
    ///
    /// The artists' names, in the service's order.
    ///
    /// # Errors
    ///
    /// Returns the provider error of a failed call.
    pub fn top_artists(&self, user_name: &str, limit: u32) -> Result<Vec<String>, ProviderError> {
        if limit == 0 {
            return Ok(Vec::new());
        }

        let response: TopArtistsResponse = self.get(vec![
            ("method".to_string(), "user.getTopArtists".to_string()),
            ("user".to_string(), user_name.to_string()),
            ("period".to_string(), "1month".to_string()),
            ("limit".to_string(), listing_limit(limit).to_string()),
        ])?;

        Ok(response
            .topartists
            .artist
            .into_iter()
            .map(|artist| artist.name)
            .filter(|name| !name.is_empty())
            .collect())
    }

    /// Sends a public, unsigned GET call.
    fn get<T: DeserializeOwned>(
        &self,
        mut params: Vec<(String, String)>,
    ) -> Result<T, ProviderError> {
        params.push(("api_key".to_string(), self.api_key.clone()));
        params.push(("format".to_string(), "json".to_string()));

        let target = format!("{}?{}", self.base_url, url::query_string(&params));
        let mut request = client::get(&target);
        request.timeout_ms = Some(REQUEST_TIMEOUT_MS);

        decode_into(exchange(&request)?)
    }

    /// Sends an authenticated, signed POST call.
    fn signed<T: DeserializeOwned>(
        &self,
        mut params: Vec<(String, String)>,
    ) -> Result<T, ProviderError> {
        params.push(("api_key".to_string(), self.api_key.clone()));
        params.push(("format".to_string(), "json".to_string()));
        signature::sign(&mut params, &self.api_secret);

        let body = url::query_string(&params);
        let request = http::Request {
            method: "POST".to_string(),
            url: self.base_url.clone(),
            headers: vec![(
                "content-type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            )],
            body: Some(body.into_bytes()),
            timeout_ms: Some(REQUEST_TIMEOUT_MS),
        };

        decode_into(exchange(&request)?)
    }
}

/// Response of a successful `track.scrobble` call.
#[derive(Debug, Default, Deserialize)]
struct ScrobbleResponse {
    /// The scrobbles Last.fm answered for, absent when it answered none.
    #[serde(default)]
    scrobbles: Scrobbles,
}

/// The `scrobbles` member of a `track.scrobble` response.
#[derive(Debug, Default, Deserialize)]
struct Scrobbles {
    /// One entry per listen the service answered for.
    #[serde(default, deserialize_with = "one_or_many")]
    scrobble: Vec<ScrobbledListen>,
    /// The counts of the answered listens.
    #[serde(default, rename = "@attr")]
    attr: ScrobbleAttributes,
}

/// One listen in a `track.scrobble` response.
#[derive(Debug, Default, Deserialize)]
struct ScrobbledListen {
    /// Why Last.fm ignored the listen; the code is `"0"` on an accepted one.
    #[serde(default, rename = "ignoredMessage")]
    ignored_message: Option<IgnoredMessage>,
}

/// The `ignoredMessage` member of a scrobbled listen.
#[derive(Debug, Default, Deserialize)]
struct IgnoredMessage {
    /// Last.fm's numeric ignore reason as text, `"0"` when the listen counted.
    #[serde(default)]
    code: String,
}

/// The `@attr` member of a `track.scrobble` response.
#[derive(Debug, Default, Deserialize)]
struct ScrobbleAttributes {
    /// How many listens of the batch Last.fm scrobbled.
    #[serde(default)]
    accepted: u32,
    /// How many listens of the batch Last.fm ignored.
    #[serde(default)]
    ignored: u32,
}

/// Fails a `track.scrobble` answer that ignored any listen.
///
/// A successful transport and a `200` status say nothing about delivery:
/// Last.fm reports each listen it dropped under `ignoredMessage` and counts the
/// drops under `@attr`, so the counts are what decides whether the batch was
/// delivered in full. The ignored listens are not a delivery, and the shared
/// provider error carries no free-form message for that variant, so the ignore
/// codes are written to the plugin log by [`Client::scrobble`] instead.
///
/// # Parameters
///
/// - `response`: the decoded answer.
///
/// # Returns
///
/// `Ok(())` when Last.fm ignored no listen of the batch.
///
/// # Errors
///
/// Returns [`ProviderError::NotFound`] when Last.fm ignored at least one
/// listen.
fn check_scrobbles(response: &ScrobbleResponse) -> Result<(), ProviderError> {
    if response.scrobbles.attr.ignored == 0 {
        return Ok(());
    }

    Err(ProviderError::NotFound)
}

/// Returns the reason codes of the listens a `track.scrobble` answer dropped.
///
/// Last.fm numbers its ignore reasons and answers `"0"` for a listen it
/// accepted, so the accepted and absent codes are dropped; what remains is the
/// reason of each dropped listen, in answer order.
///
/// # Parameters
///
/// - `response`: the decoded answer.
///
/// # Returns
///
/// The non-zero codes, empty when the answer dropped no listen.
fn ignore_codes(response: &ScrobbleResponse) -> Vec<&str> {
    response
        .scrobbles
        .scrobble
        .iter()
        .filter_map(|listen| listen.ignored_message.as_ref())
        .map(|message| message.code.as_str())
        .filter(|code| !code.is_empty() && *code != "0")
        .collect()
}

/// Reads a member Last.fm sends as one object or as an array of objects.
///
/// Last.fm's JSON form collapses a one-element list to a bare object, so a
/// single-listen batch answers with `"scrobble": {...}` instead of
/// `"scrobble": [{...}]`. An absent or null member reads as no entries.
///
/// # Errors
///
/// Returns the deserializer's error when an entry does not have the expected
/// shape.
fn one_or_many<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let value = Option::<Value>::deserialize(deserializer)?;

    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(entries)) => entries
            .into_iter()
            .map(|entry| serde_json::from_value(entry).map_err(serde::de::Error::custom))
            .collect(),
        Some(entry) => serde_json::from_value(entry)
            .map(|entry| vec![entry])
            .map_err(serde::de::Error::custom),
    }
}

/// Sends a request and returns the JSON body, mapping an error body.
///
/// # Errors
///
/// Returns the provider error of a refused request, of a non-success response
/// without an error body, and of a body that is not JSON.
fn exchange(request: &http::Request) -> Result<Value, ProviderError> {
    let response = client::send(request)?;
    decode_response(response.status, &response.body)
}

/// Decodes a response status and body.
///
/// Last.fm answers a failed call with an `error` and a `message` member, often
/// under an HTTP error status, so the body is inspected before the status.
///
/// # Parameters
///
/// - `status`: the HTTP status.
/// - `body`: the raw response body.
///
/// # Returns
///
/// The decoded body when the call succeeded.
///
/// # Errors
///
/// Returns the mapped Last.fm error when the body carries one, the status error
/// otherwise, and [`ProviderError::Unavailable`] when a successful response is
/// not JSON.
fn decode_response(status: u16, body: &[u8]) -> Result<Value, ProviderError> {
    let parsed = serde_json::from_slice::<Value>(body).ok();

    if let Some(value) = &parsed
        && let Some(error) = value.get("error")
    {
        let message = value.get("message").and_then(Value::as_str);
        return Err(api_error(error, message));
    }

    if !(200..300).contains(&status) {
        return Err(status_error(status, body));
    }

    parsed.ok_or_else(|| {
        ProviderError::Unavailable("the Last.fm response body is not JSON".to_string())
    })
}

/// Deserializes a JSON value into a response type.
fn decode_into<T: DeserializeOwned>(value: Value) -> Result<T, ProviderError> {
    serde_json::from_value(value)
        .map_err(|error| ProviderError::Internal(format!("unexpected Last.fm response: {error}")))
}

/// Maps Last.fm's numeric error code to a provider error.
fn api_error(error: &Value, message: Option<&str>) -> ProviderError {
    let code = error
        .as_i64()
        .or_else(|| error.as_str().and_then(|code| code.trim().parse().ok()))
        .unwrap_or(0);
    let message = message.unwrap_or("the Last.fm call failed");

    match code {
        4 | 9 | 10 | 15 | 26 => {
            ProviderError::Unauthorized(format!("Last.fm error {code}: {message}"))
        }
        6 => ProviderError::NotFound,
        29 => ProviderError::RateLimited(RATE_LIMIT_RETRY_MS),
        11 | 16 => ProviderError::Unavailable(format!("Last.fm error {code}: {message}")),
        _ => ProviderError::Unavailable(format!("Last.fm error {code}: {message}")),
    }
}

/// Maps a non-success status without an error body.
fn status_error(status: u16, body: &[u8]) -> ProviderError {
    let message = excerpt(body);

    match status {
        401 | 403 => ProviderError::Unauthorized(message),
        404 => ProviderError::NotFound,
        429 => ProviderError::RateLimited(RATE_LIMIT_RETRY_MS),
        status if (500..600).contains(&status) => {
            ProviderError::Unavailable(format!("HTTP {status}: {message}"))
        }
        status => ProviderError::Internal(format!("HTTP {status}: {message}")),
    }
}

/// Returns an excerpt of a response body for an error message.
fn excerpt(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let text = text.trim();

    match text.char_indices().nth(ERROR_BODY_CHARS) {
        Some((index, _)) => format!("{}...", &text[..index]),
        None => text.to_string(),
    }
}

/// Builds the query parameters of `track.getSimilar`.
///
/// The title is stripped of featured-artist and edition details and
/// `autocorrect` lets Last.fm fix spelling, the way the artist calls do.
fn similar_tracks_params(seed: &TrackSeed, limit: u32) -> Vec<(String, String)> {
    vec![
        ("method".to_string(), "track.getSimilar".to_string()),
        (
            "artist".to_string(),
            seed.artists.first().cloned().unwrap_or_default(),
        ),
        (
            "track".to_string(),
            crate::discovery::clean_title(&seed.title),
        ),
        ("limit".to_string(), listing_limit(limit).to_string()),
        ("autocorrect".to_string(), "1".to_string()),
    ]
}

/// Returns a listing limit capped at what the service accepts.
fn listing_limit(limit: u32) -> u32 {
    limit.min(MAX_LISTING_LIMIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decodes a `track.scrobble` body the way [`Client::scrobble`] does.
    ///
    /// # Parameters
    ///
    /// - `body`: the raw response body.
    ///
    /// # Returns
    ///
    /// The decoded answer; the input is a valid successful body.
    fn decode_scrobbles(body: &str) -> ScrobbleResponse {
        let value =
            decode_response(200, body.as_bytes()).expect("the fixture body is a 200 JSON answer");

        decode_into(value).expect("the fixture body has the scrobble answer shape")
    }

    /// Asserts that a batch Last.fm partly ignored is not reported delivered.
    #[test]
    fn fails_a_batch_last_fm_partly_ignored() {
        let response = decode_scrobbles(include_str!("fixtures/scrobbles_ignored.json"));

        assert_eq!(response.scrobbles.attr.accepted, 2);
        assert_eq!(response.scrobbles.attr.ignored, 1);
        assert_eq!(ignore_codes(&response), vec!["1"]);
        assert!(matches!(
            check_scrobbles(&response),
            Err(ProviderError::NotFound)
        ));
    }

    /// Asserts that a fully accepted batch is reported delivered.
    #[test]
    fn delivers_a_fully_accepted_batch() {
        let response = decode_scrobbles(include_str!("fixtures/scrobbles_accepted.json"));

        assert_eq!(response.scrobbles.scrobble.len(), 2);
        assert!(check_scrobbles(&response).is_ok());
    }

    /// Asserts that a one-listen answer decodes from its collapsed object form.
    #[test]
    fn decodes_a_single_scrobble_object() {
        let response = decode_scrobbles(include_str!("fixtures/scrobbles_single.json"));

        assert_eq!(response.scrobbles.scrobble.len(), 1);
        assert_eq!(response.scrobbles.attr.accepted, 1);
        assert!(check_scrobbles(&response).is_ok());
    }

    /// Asserts that `track.getSimilar` sends the stripped title and asks for
    /// autocorrection.
    #[test]
    fn similar_tracks_requests_autocorrect_and_a_stripped_title() {
        let seed = TrackSeed {
            title: "Money Trees (feat. Jay Rock)".to_string(),
            artists: vec!["Kendrick Lamar".to_string()],
            ids: Vec::new(),
        };
        let params = similar_tracks_params(&seed, 10);

        assert!(params.contains(&("method".to_string(), "track.getSimilar".to_string())));
        assert!(params.contains(&("artist".to_string(), "Kendrick Lamar".to_string())));
        assert!(params.contains(&("track".to_string(), "Money Trees".to_string())));
        assert!(params.contains(&("autocorrect".to_string(), "1".to_string())));
    }

    /// Asserts that an error member of a 200 response is mapped.
    #[test]
    fn maps_an_error_member() {
        assert!(matches!(
            decode_response(200, br#"{"error":4,"message":"Invalid session key"}"#),
            Err(ProviderError::Unauthorized(message)) if message.contains("Invalid session key")
        ));
        assert!(matches!(
            decode_response(200, br#"{"error":29,"message":"Rate limit exceeded"}"#),
            Err(ProviderError::RateLimited(1_000))
        ));
        assert!(matches!(
            decode_response(200, br#"{"error":6,"message":"User not found"}"#),
            Err(ProviderError::NotFound)
        ));
    }

    /// Asserts that an error body wins over a non-success status.
    #[test]
    fn reads_the_error_body_of_a_failed_status() {
        assert!(matches!(
            decode_response(400, br#"{"error":6,"message":"User not found"}"#),
            Err(ProviderError::NotFound)
        ));
    }

    /// Asserts the status mapping for a body without an error member.
    #[test]
    fn maps_statuses_without_an_error_body() {
        assert!(matches!(
            decode_response(401, b"denied"),
            Err(ProviderError::Unauthorized(_))
        ));
        assert!(matches!(
            decode_response(503, b"maintenance"),
            Err(ProviderError::Unavailable(message)) if message == "HTTP 503: maintenance"
        ));
        assert!(matches!(
            decode_response(502, b"<html>bad gateway</html>"),
            Err(ProviderError::Unavailable(_))
        ));
    }

    /// Asserts that a successful body decodes and a non-JSON one does not.
    #[test]
    fn decodes_a_successful_body() {
        let value = decode_response(200, br#"{"session":{"name":"rj","key":"k"}}"#).unwrap();

        assert_eq!(value["session"]["name"], "rj");
        assert!(matches!(
            decode_response(200, b"<lfm status=\"ok\"/>"),
            Err(ProviderError::Unavailable(_))
        ));
    }

    /// Asserts client validation of the base URL and credentials.
    #[test]
    fn validates_the_client_configuration() {
        assert!(Client::new("https://ws.audioscrobbler.com/2.0/", "k", "s").is_ok());
        assert!(matches!(
            Client::new("ws.audioscrobbler.com", "k", "s"),
            Err(ProviderError::InvalidConfig(_))
        ));
        assert!(matches!(
            Client::new("https://ws.audioscrobbler.com/2.0/", "", "s"),
            Err(ProviderError::InvalidConfig(_))
        ));
        assert!(matches!(
            Client::new("https://ws.audioscrobbler.com/2.0/", "k", " "),
            Err(ProviderError::InvalidConfig(_))
        ));
    }
}
