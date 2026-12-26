//! Recommendation planning over Last.fm's similarity data.
//!
//! Last.fm has no recommendation method of its own, so the plugin composes one
//! from three public listings: the listener's top artists of the last month,
//! the artists similar to each of them, and each similar artist's top tracks.
//! The track lists are interleaved round-robin so one prolific artist cannot
//! fill the front of the result, and the interleaved list is cut to the requested limit.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use hearthsound_plugin::scrobble_discovery_link_provider::exports::hearthsound::plugin::discovery::{
    ArtistSeed, SuggestedArtist, SuggestedTrack,
};
use hearthsound_plugin::types::ProviderError;

/// Number of the listener's top artists a recommendation reads.
const TOP_ARTISTS: u32 = 3;

/// Number of similar artists read for each top artist.
const SIMILAR_ARTISTS: u32 = 3;

/// Number of top tracks read for each similar artist.
const TOP_TRACKS: u32 = 3;

/// The Last.fm listings a recommendation is composed from.
pub trait RecommendationApi {
    /// Returns the listener's most played artists of the last month.
    ///
    /// # Parameters
    ///
    /// - `user_name`: the listener's Last.fm user name.
    /// - `limit`: most artists to return.
    ///
    /// # Errors
    ///
    /// Returns the provider error of a failed call.
    fn top_artists(&self, user_name: &str, limit: u32) -> Result<Vec<String>, ProviderError>;

    /// Returns the artists similar to a seed.
    ///
    /// # Parameters
    ///
    /// - `seed`: the seed artist.
    /// - `limit`: most artists to return.
    ///
    /// # Errors
    ///
    /// Returns the provider error of a failed call.
    fn similar_artists(
        &self,
        seed: &ArtistSeed,
        limit: u32,
    ) -> Result<Vec<SuggestedArtist>, ProviderError>;

    /// Returns an artist's most played tracks.
    ///
    /// # Parameters
    ///
    /// - `seed`: the artist.
    /// - `limit`: most tracks to return.
    ///
    /// # Errors
    ///
    /// Returns the provider error of a failed call.
    fn top_tracks(
        &self,
        seed: &ArtistSeed,
        limit: u32,
    ) -> Result<Vec<SuggestedTrack>, ProviderError>;
}

impl RecommendationApi for crate::api::Client {
    fn top_artists(&self, user_name: &str, limit: u32) -> Result<Vec<String>, ProviderError> {
        crate::api::Client::top_artists(self, user_name, limit)
    }

    fn similar_artists(
        &self,
        seed: &ArtistSeed,
        limit: u32,
    ) -> Result<Vec<SuggestedArtist>, ProviderError> {
        crate::api::Client::similar_artists(self, seed, limit)
    }

    fn top_tracks(
        &self,
        seed: &ArtistSeed,
        limit: u32,
    ) -> Result<Vec<SuggestedTrack>, ProviderError> {
        crate::api::Client::top_tracks(self, seed, limit)
    }
}

/// Builds a listener's recommended tracks.
///
/// # Parameters
///
/// - `api`: the Last.fm listings to read.
/// - `user_name`: the listener's Last.fm user name.
/// - `limit`: most tracks to return; zero returns nothing without a call.
///
/// # Returns
///
/// The interleaved tracks, cut to `limit`.
///
/// # Errors
///
/// Returns the provider error of the first failed listing.
pub fn recommended(
    api: &dyn RecommendationApi,
    user_name: &str,
    limit: u32,
) -> Result<Vec<SuggestedTrack>, ProviderError> {
    if limit == 0 {
        return Ok(Vec::new());
    }

    let top_artists = api.top_artists(user_name, TOP_ARTISTS)?;
    let mut groups = Vec::new();
    let mut top_tracks = BTreeMap::new();

    for name in top_artists.iter().take(TOP_ARTISTS as usize) {
        let seed = ArtistSeed {
            name: name.clone(),
            ids: Vec::new(),
        };
        let similar = api.similar_artists(&seed, SIMILAR_ARTISTS)?;
        let mut group = Vec::new();

        for artist in similar.iter().take(SIMILAR_ARTISTS as usize) {
            if artist.name.is_empty() {
                continue;
            }
            if !top_tracks.contains_key(&artist.name) {
                let seed = ArtistSeed {
                    name: artist.name.clone(),
                    ids: artist.ids.clone(),
                };
                let tracks = api.top_tracks(&seed, TOP_TRACKS)?;
                top_tracks.insert(artist.name.clone(), tracks);
            }
            group.push(artist.name.clone());
        }

        groups.push(group);
    }

    Ok(interleave(&groups, &top_tracks, limit as usize))
}

/// Interleaves the per-artist track lists and cuts them to a limit.
///
/// # Parameters
///
/// - `groups`: artist names to interleave, grouped by the top artist they were
///   read for; an artist repeated across groups contributes its tracks once.
/// - `top_tracks`: each artist's tracks in the service's order.
/// - `limit`: most tracks to return.
///
/// # Returns
///
/// One track per list in turn, then the next track of every non-empty list,
/// and so on, in group order, cut to `limit`.
pub fn interleave(
    groups: &[Vec<String>],
    top_tracks: &BTreeMap<String, Vec<SuggestedTrack>>,
    limit: usize,
) -> Vec<SuggestedTrack> {
    let mut seen = BTreeSet::new();
    let lists: Vec<&Vec<SuggestedTrack>> = groups
        .iter()
        .flatten()
        .filter(|name| seen.insert((*name).clone()))
        .filter_map(|name| top_tracks.get(name))
        .collect();
    let longest = lists.iter().map(|list| list.len()).max().unwrap_or(0);
    let mut interleaved = Vec::new();

    'outer: for index in 0..longest {
        for list in &lists {
            if let Some(track) = list.get(index) {
                interleaved.push(track.clone());
                if interleaved.len() == limit {
                    break 'outer;
                }
            }
        }
    }

    interleaved
}

/// Removes featured-artist and edition details from a title.
///
/// Last.fm matches titles strictly enough that `Numb (Remastered)` and
/// `Money Trees (feat. Jay Rock)` must be folded to `Numb` and `Money Trees`
/// before the call. Brackets that name a featured artist or an edition, a
/// trailing edition segment after a dash, and a trailing featured-artist credit
/// are dropped.
///
/// # Parameters
///
/// - `text`: the track title.
///
/// # Returns
///
/// The trimmed title without featured or edition details.
pub(crate) fn clean_title(text: &str) -> String {
    let mut stripped = String::with_capacity(text.len());
    let mut chars = text.char_indices().peekable();
    while let Some((_, ch)) = chars.next() {
        let close = match ch {
            '(' => Some(')'),
            '[' => Some(']'),
            _ => None,
        };
        if let Some(close) = close {
            let content_start = chars.peek().map_or(text.len(), |(index, _)| *index);
            if let Some(offset) = text[content_start..].find(close) {
                let end = content_start + offset;
                if is_ignorable_bracket(&text[content_start..end]) {
                    while let Some(&(_, next)) = chars.peek() {
                        chars.next();
                        if next == close {
                            break;
                        }
                    }
                    continue;
                }
            }
        }
        stripped.push(ch);
    }
    if let Some(position) = stripped.rfind(" - ")
        && contains_edition_word(&stripped[position + 3..])
    {
        stripped.truncate(position);
    }
    let lower = stripped.to_ascii_lowercase();
    let mut cut: Option<usize> = None;
    for marker in [" featuring ", " feat. ", " feat ", " ft. ", " ft "] {
        if let Some(position) = lower.find(marker) {
            cut = Some(cut.map_or(position, |current| current.min(position)));
        }
    }
    if let Some(position) = cut {
        stripped.truncate(position);
    }
    stripped.trim().to_owned()
}

/// Reports whether bracket content names a featured artist or an edition.
fn is_ignorable_bracket(content: &str) -> bool {
    starts_with_credit_word(content) || contains_edition_word(content)
}

/// Reports whether text starts with a featured-artist word.
fn starts_with_credit_word(content: &str) -> bool {
    let lower = content.trim().to_ascii_lowercase();
    for word in ["featuring", "feat", "ft", "with"] {
        if let Some(rest) = lower.strip_prefix(word)
            && (rest.is_empty() || rest.starts_with([' ', '.', ',', ':', ';', '-', '(', '[']))
        {
            return true;
        }
    }
    false
}

/// Reports whether text names an edition.
fn contains_edition_word(text: &str) -> bool {
    let folded = text.to_ascii_lowercase();
    [
        "remaster",
        "deluxe",
        "edition",
        "anniversary",
        "mono",
        "stereo",
        "expanded",
        "bonus",
    ]
    .iter()
    .any(|word| folded.contains(word))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use crate::lastfm::{SimilarArtistsResponse, TopArtistsResponse, TopTracksResponse};
    use crate::map;

    use super::*;

    /// A recommendation source that answers from checked-in fixtures or from
    /// canned lists and records the limits it was asked for.
    #[derive(Default)]
    struct Fake {
        top: Vec<String>,
        similar: BTreeMap<String, Vec<SuggestedArtist>>,
        tracks: BTreeMap<String, Vec<SuggestedTrack>>,
        calls: RefCell<Vec<(String, u32)>>,
    }

    impl RecommendationApi for Fake {
        fn top_artists(&self, _user_name: &str, limit: u32) -> Result<Vec<String>, ProviderError> {
            self.calls
                .borrow_mut()
                .push(("top_artists".to_string(), limit));

            Ok(self.top.clone())
        }

        fn similar_artists(
            &self,
            seed: &ArtistSeed,
            limit: u32,
        ) -> Result<Vec<SuggestedArtist>, ProviderError> {
            self.calls
                .borrow_mut()
                .push((format!("similar_artists:{}", seed.name), limit));

            Ok(self.similar.get(&seed.name).cloned().unwrap_or_default())
        }

        fn top_tracks(
            &self,
            seed: &ArtistSeed,
            limit: u32,
        ) -> Result<Vec<SuggestedTrack>, ProviderError> {
            self.calls
                .borrow_mut()
                .push((format!("top_tracks:{}", seed.name), limit));

            Ok(self.tracks.get(&seed.name).cloned().unwrap_or_default())
        }
    }

    /// Builds a suggested track with the given title.
    fn track(title: &str) -> SuggestedTrack {
        SuggestedTrack {
            title: title.to_string(),
            artists: Vec::new(),
            album: None,
            duration_ms: None,
            ids: Vec::new(),
            score: None,
        }
    }

    /// Builds a suggested artist with the given name.
    fn artist(name: &str) -> SuggestedArtist {
        SuggestedArtist {
            name: name.to_string(),
            ids: Vec::new(),
            score: None,
        }
    }

    /// Asserts that the listener's top artists, their similar artists and each
    /// similar artist's top tracks are read three at a time.
    #[test]
    fn reads_the_recommendation_sources() {
        let mut similar = BTreeMap::new();
        similar.insert(
            "Radiohead".to_string(),
            vec![artist("Portishead"), artist("Massive Attack")],
        );
        similar.insert(
            "Portishead".to_string(),
            vec![artist("Massive Attack"), artist("Burial")],
        );
        let mut tracks = BTreeMap::new();
        for name in ["Portishead", "Massive Attack", "Burial"] {
            tracks.insert(
                name.to_string(),
                vec![track("One"), track("Two"), track("Three")],
            );
        }
        let fake = Fake {
            top: vec!["Radiohead".to_string()],
            similar,
            tracks,
            calls: RefCell::new(Vec::new()),
        };

        let recommended = recommended(&fake, "rj", 3).unwrap();

        assert_eq!(recommended.len(), 3);
        assert_eq!(
            fake.calls.borrow().as_slice(),
            [
                ("top_artists".to_string(), 3),
                ("similar_artists:Radiohead".to_string(), 3),
                ("top_tracks:Portishead".to_string(), 3),
                ("top_tracks:Massive Attack".to_string(), 3),
            ]
        );
    }

    /// Asserts round-robin interleaving and the cut to the limit.
    #[test]
    fn interleaves_the_artist_lists_and_cuts_to_the_limit() {
        let groups = vec![
            vec!["A".to_string(), "B".to_string(), "C".to_string()],
            vec!["D".to_string(), "E".to_string(), "F".to_string()],
        ];
        let mut tracks = BTreeMap::new();
        for name in ["A", "B", "C", "D", "E", "F"] {
            tracks.insert(
                (*name).to_string(),
                vec![
                    track(&format!("{name}1")),
                    track(&format!("{name}2")),
                    track(&format!("{name}3")),
                ],
            );
        }

        let interleaved: Vec<String> = interleave(&groups, &tracks, 8)
            .into_iter()
            .map(|track| track.title)
            .collect();

        assert_eq!(
            interleaved,
            vec!["A1", "B1", "C1", "D1", "E1", "F1", "A2", "B2"]
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>()
        );
    }

    /// Asserts that an artist repeated across groups contributes once.
    #[test]
    fn does_not_repeat_an_artist() {
        let groups = vec![
            vec!["A".to_string(), "B".to_string()],
            vec!["B".to_string(), "C".to_string()],
        ];
        let mut tracks = BTreeMap::new();
        for name in ["A", "B", "C"] {
            tracks.insert(name.to_string(), vec![track(name)]);
        }

        let interleaved: Vec<String> = interleave(&groups, &tracks, 10)
            .into_iter()
            .map(|track| track.title)
            .collect();

        assert_eq!(interleaved, vec!["A", "B", "C"]);
    }

    /// Asserts that a zero limit returns nothing without asking Last.fm.
    #[test]
    fn a_zero_limit_makes_no_call() {
        let fake = Fake::default();

        assert!(recommended(&fake, "rj", 0).unwrap().is_empty());
        assert!(fake.calls.borrow().is_empty());
    }

    /// Asserts that featured-artist and edition details are stripped.
    #[test]
    fn cleans_titles_before_similar_tracks() {
        assert_eq!(clean_title("Numb (Remastered)"), "Numb");
        assert_eq!(clean_title("Money Trees (feat. Jay Rock)"), "Money Trees");
        assert_eq!(clean_title("Money Trees feat. Jay Rock"), "Money Trees");
        assert_eq!(
            clean_title("Come Together - Remastered 2009"),
            "Come Together"
        );
        assert_eq!(clean_title("Song (Live)"), "Song (Live)");
    }

    /// Asserts that the listing fixtures map to recommendation sources.
    #[test]
    fn maps_the_listing_fixtures() {
        let top: TopArtistsResponse =
            serde_json::from_str(include_str!("fixtures/top_artists.json")).unwrap();
        let similar: SimilarArtistsResponse =
            serde_json::from_str(include_str!("fixtures/similar_artists.json")).unwrap();
        let tracks: TopTracksResponse =
            serde_json::from_str(include_str!("fixtures/top_tracks.json")).unwrap();

        let top_names: Vec<String> = top
            .topartists
            .artist
            .iter()
            .map(|artist| artist.name.clone())
            .collect();
        let similar_names: Vec<String> = similar
            .similarartists
            .artist
            .iter()
            .map(|artist| map::suggested_artist(artist).name)
            .collect();
        let track_titles: Vec<String> = tracks
            .toptracks
            .track
            .iter()
            .map(|track| map::suggested_track(track).title)
            .collect();

        assert_eq!(top_names, vec!["Radiohead", "Portishead"]);
        assert_eq!(similar_names, vec!["Portishead", "Massive Attack"]);
        assert_eq!(track_titles, vec!["Glory Box", "Teardrop"]);
    }
}
