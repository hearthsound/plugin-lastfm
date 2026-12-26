//! Serde types for the Last.fm web service responses.
//!
//! Last.fm is inconsistent about number types: a duration is a JSON number on
//! one method and a quoted string on another, and an artist match score is a
//! number on `track.getSimilar` and a quoted string on `artist.getSimilar`. The
//! deserializers here accept both forms, so one record type serves every
//! method.

use serde::Deserialize;
use serde::Deserializer;
use serde_json::Value;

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

/// An artist reference embedded in another record.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ArtistRef {
    /// The artist's name.
    #[serde(default)]
    pub name: String,
    /// The artist's MusicBrainz id, empty when Last.fm has none.
    #[serde(default)]
    pub mbid: String,
}

/// An album reference embedded in another record.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AlbumRef {
    /// The album's title.
    #[serde(default)]
    pub title: String,
    /// The album's MusicBrainz id, empty when Last.fm has none.
    #[serde(default)]
    pub mbid: String,
}

/// One track entry of `track.getSimilar` or `artist.getTopTracks`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TrackEntry {
    /// The track's title.
    #[serde(default)]
    pub name: String,
    /// The credited artist.
    #[serde(default)]
    pub artist: Option<ArtistRef>,
    /// The album the track belongs to.
    #[serde(default)]
    pub album: Option<AlbumRef>,
    /// The track's length in seconds.
    #[serde(default, deserialize_with = "option_u64")]
    pub duration: Option<u64>,
    /// The track's MusicBrainz id, empty when Last.fm has none.
    #[serde(default)]
    pub mbid: String,
    /// Similarity to the seed, from 0 to 1, on similarity listings.
    #[serde(default, rename = "match", deserialize_with = "option_f32")]
    pub score: Option<f32>,
}

/// One artist entry of `artist.getSimilar` or `user.getTopArtists`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ArtistEntry {
    /// The artist's name.
    #[serde(default)]
    pub name: String,
    /// The artist's MusicBrainz id, empty when Last.fm has none.
    #[serde(default)]
    pub mbid: String,
    /// Similarity to the seed, from 0 to 1, on similarity listings.
    #[serde(default, rename = "match", deserialize_with = "option_f32")]
    pub score: Option<f32>,
}

/// The `track` array of a track listing.
#[derive(Debug, Default, Deserialize)]
pub struct TrackList {
    /// The entries, absent when the response holds none.
    #[serde(default)]
    pub track: Vec<TrackEntry>,
}

/// The `artist` array of an artist listing.
#[derive(Debug, Default, Deserialize)]
pub struct ArtistList {
    /// The entries, absent when the response holds none.
    #[serde(default)]
    pub artist: Vec<ArtistEntry>,
}

/// Response of `track.getSimilar`.
#[derive(Debug, Deserialize)]
pub struct SimilarTracksResponse {
    /// The similar tracks.
    #[serde(default)]
    pub similartracks: TrackList,
}

/// Response of `artist.getSimilar`.
#[derive(Debug, Deserialize)]
pub struct SimilarArtistsResponse {
    /// The similar artists.
    #[serde(default)]
    pub similarartists: ArtistList,
}

/// Response of `artist.getTopTracks`.
#[derive(Debug, Deserialize)]
pub struct TopTracksResponse {
    /// The artist's most played tracks.
    #[serde(default)]
    pub toptracks: TrackList,
}

/// Response of `tag.getTopTracks`.
#[derive(Debug, Deserialize)]
pub struct TagTopTracksResponse {
    /// The tag's most played tracks.
    #[serde(default)]
    pub tracks: TrackList,
}

/// Response of `user.getTopArtists`.
#[derive(Debug, Deserialize)]
pub struct TopArtistsResponse {
    /// The listener's most played artists.
    #[serde(default)]
    pub topartists: ArtistList,
}

/// Reads a number that Last.fm may send as a JSON number or a quoted string.
fn option_u64<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;

    Ok(value.and_then(|value| match value {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }))
}

/// Reads a decimal that Last.fm may send as a JSON number or a quoted string.
fn option_f32<'de, D>(deserializer: D) -> Result<Option<f32>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;

    Ok(value.and_then(|value| match value {
        Value::Number(number) => number.as_f64().map(|number| number as f32),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }))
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

    /// Asserts that durations and match scores decode from both JSON shapes.
    #[test]
    fn accepts_numbers_and_strings_for_numeric_fields() {
        let numeric: TrackEntry = serde_json::from_str(
            r#"{"name":"A","duration":245,"match":0.91,"artist":{"name":"B"}}"#,
        )
        .unwrap();
        let quoted: TrackEntry = serde_json::from_str(
            r#"{"name":"A","duration":"245","match":"0.91","artist":{"name":"B"}}"#,
        )
        .unwrap();

        assert_eq!(numeric.duration, Some(245));
        assert_eq!(quoted.duration, Some(245));
        assert_eq!(numeric.score, Some(0.91));
        assert_eq!(quoted.score, Some(0.91));
    }

    /// Asserts that the tag top-tracks fixture decodes the tracks and artists.
    #[test]
    fn decodes_tag_top_tracks() {
        let response: TagTopTracksResponse =
            serde_json::from_str(include_str!("fixtures/tag_top_tracks.json")).unwrap();

        assert_eq!(response.tracks.track.len(), 2);
        assert_eq!(response.tracks.track[0].name, "Creep");
        assert_eq!(
            response.tracks.track[0]
                .artist
                .as_ref()
                .map(|artist| artist.name.as_str()),
            Some("Radiohead")
        );
    }

    /// Asserts that the tag top-artists fixture decodes the artists.
    #[test]
    fn decodes_tag_top_artists() {
        let response: TopArtistsResponse =
            serde_json::from_str(include_str!("fixtures/tag_top_artists.json")).unwrap();

        assert_eq!(response.topartists.artist.len(), 2);
        assert_eq!(response.topartists.artist[0].name, "Radiohead");
        assert_eq!(
            response.topartists.artist[0].mbid,
            "a74b1b7f-71a5-4011-9441-d0b5e4122711"
        );
    }

    /// Asserts that an empty artist listing decodes to an empty vector.
    #[test]
    fn tolerates_missing_lists() {
        let response: SimilarArtistsResponse =
            serde_json::from_str(r#"{"similarartists":{"@attr":{}}}"#).unwrap();

        assert!(response.similarartists.artist.is_empty());
    }
}
