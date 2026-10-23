# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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
[0.1.0]: https://github.com/hearthsound/plugin-lastfm/releases/tag/v0.1.0
