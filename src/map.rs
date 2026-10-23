//! Last.fm records to discovery records.

use hearthsound_plugin::scrobble_discovery_link_provider::exports::hearthsound::plugin::discovery::{
    SuggestedArtist, SuggestedTrack,
};
use hearthsound_plugin::types::IdPair;

use crate::lastfm::{ArtistEntry, TrackEntry};

/// Converts a track entry to a suggested track.
///
/// # Parameters
///
/// - `entry`: a track from a similarity or chart listing.
///
/// # Returns
///
/// The title, the credited artist, the album title, the length in milliseconds
/// and the MusicBrainz ids Last.fm knows. The similarity score is carried over
/// when the listing reports one.
pub fn suggested_track(entry: &TrackEntry) -> SuggestedTrack {
    let mut ids = Vec::new();
    if !entry.mbid.is_empty() {
        ids.push(IdPair {
            namespace: "mb-recording".to_string(),
            value: entry.mbid.clone(),
        });
    }
    if let Some(artist) = &entry.artist
        && !artist.mbid.is_empty()
    {
        ids.push(IdPair {
            namespace: "mb-artist".to_string(),
            value: artist.mbid.clone(),
        });
    }
    if let Some(album) = &entry.album
        && !album.mbid.is_empty()
    {
        ids.push(IdPair {
            namespace: "mb-release".to_string(),
            value: album.mbid.clone(),
        });
    }

    let artists = entry
        .artist
        .as_ref()
        .map(|artist| artist.name.clone())
        .filter(|name| !name.is_empty())
        .into_iter()
        .collect();

    SuggestedTrack {
        title: entry.name.clone(),
        artists,
        album: entry
            .album
            .as_ref()
            .map(|album| album.title.clone())
            .filter(|title| !title.is_empty()),
        duration_ms: entry
            .duration
            .and_then(|seconds| u32::try_from(seconds.saturating_mul(1000)).ok()),
        ids,
        score: entry.score,
    }
}

/// Converts an artist entry to a suggested artist.
///
/// # Parameters
///
/// - `entry`: an artist from a similarity or chart listing.
///
/// # Returns
///
/// The name, the MusicBrainz id when Last.fm knows one, and the similarity
/// score when the listing reports one.
pub fn suggested_artist(entry: &ArtistEntry) -> SuggestedArtist {
    let mut ids = Vec::new();
    if !entry.mbid.is_empty() {
        ids.push(IdPair {
            namespace: "mb-artist".to_string(),
            value: entry.mbid.clone(),
        });
    }

    SuggestedArtist {
        name: entry.name.clone(),
        ids,
        score: entry.score,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asserts that a similar track carries its names, length and ids.
    #[test]
    fn maps_a_similar_track() {
        let entry: TrackEntry = serde_json::from_str(
            r#"{
                "name": "Pyramid Song",
                "duration": 293,
                "mbid": "rec-1",
                "match": 0.92,
                "artist": {"name": "Radiohead", "mbid": "art-1"},
                "album": {"title": "Amnesiac", "mbid": "rel-1"}
            }"#,
        )
        .unwrap();

        let track = suggested_track(&entry);

        assert_eq!(track.title, "Pyramid Song");
        assert_eq!(track.artists, vec!["Radiohead".to_string()]);
        assert_eq!(track.album, Some("Amnesiac".to_string()));
        assert_eq!(track.duration_ms, Some(293_000));
        assert_eq!(track.score, Some(0.92));
        let ids: Vec<(&str, &str)> = track
            .ids
            .iter()
            .map(|id| (id.namespace.as_str(), id.value.as_str()))
            .collect();

        assert_eq!(
            ids,
            vec![
                ("mb-recording", "rec-1"),
                ("mb-artist", "art-1"),
                ("mb-release", "rel-1"),
            ]
        );
    }

    /// Asserts that empty MusicBrainz fields do not become ids.
    #[test]
    fn skips_empty_ids() {
        let entry: TrackEntry =
            serde_json::from_str(r#"{"name":"A","mbid":"","artist":{"name":"B","mbid":""}}"#)
                .unwrap();

        assert!(suggested_track(&entry).ids.is_empty());
    }

    /// Asserts that an artist entry carries its name, id and score.
    #[test]
    fn maps_a_similar_artist() {
        let entry: ArtistEntry =
            serde_json::from_str(r#"{"name":"Portishead","mbid":"art-2","match":"0.77"}"#).unwrap();

        let artist = suggested_artist(&entry);

        assert_eq!(artist.name, "Portishead");
        assert_eq!(artist.score, Some(0.77));
        let ids: Vec<(&str, &str)> = artist
            .ids
            .iter()
            .map(|id| (id.namespace.as_str(), id.value.as_str()))
            .collect();

        assert_eq!(ids, vec![("mb-artist", "art-2")]);
    }
}
