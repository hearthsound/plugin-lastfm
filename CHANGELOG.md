# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.3.1] - 2026-12-26

### Fixed

- `track.getSimilar` strips featured-artist and edition details from the title
  and sends `autocorrect=1`, and a not-found answer becomes an empty list.

## [0.3.0] - 2026-12-25

### Added

- Genre discovery: `genre-top-tracks` and `genre-top-artists` backed by
  Last.fm `tag.getTopTracks` and `tag.getTopArtists`; built against the
  `hearthsound:plugin@0.8.0` API (plugin-sdk v0.8.0).

## [0.2.0] - 2026-10-25

### Changed

- Build against the `hearthsound:plugin@0.4.0` API (plugin-sdk v0.4.0).

### Fixed

- A `track.scrobble` answer that ignored any listen now fails the batch instead
  of counting every listen as delivered, so the server re-sends it row by row
  and parks only the listens Last.fm refused. The reason codes of the ignored
  listens are written to the plugin log.

## [0.1.0] - 2026-10-23

### Added

- The repository scaffolding: the crate manifest, the toolchain pin, the dual
  MIT/Apache-2.0 license files, the plugin manifest and this changelog.
- Last.fm request signing and the web service client, with offline response
  fixtures for the unit tests.
- The scrobble interface: now playing, batched finished listens and love/unlove
  feedback, paced and batched to the limits Last.fm accepts.
- Account linking through Last.fm's web authentication page: the approval URL,
  the signed session exchange and the stored account config.
- The discovery interface: similar tracks and artists, an artist's top tracks,
  and per-user recommendations composed from the listener's top artists,
  interleaved round-robin and cut to the requested limit.
- A CI workflow that formats, lints, tests, builds, checks and packs the
  plugin, and uploads the archive.

[Unreleased]: https://github.com/hearthsound/plugin-lastfm/commits/main
[0.2.0]: https://github.com/hearthsound/plugin-lastfm/releases/tag/v0.2.0
[0.1.0]: https://github.com/hearthsound/plugin-lastfm/releases/tag/v0.1.0
