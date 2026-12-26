# Hearthsound Last.fm plugin

A [Hearthsound](https://github.com/hearthsound) plugin backed by
[Last.fm](https://www.last.fm/api). It compiles to a WebAssembly component that
implements the `scrobble` and `discovery` provider interfaces and the
`account-link` capability, so a Hearthsound server can report now playing and
finished listens, mirror a listener's love of a track, suggest music from
Last.fm's similarity data, and connect a listener's Last.fm account through
Last.fm's web authentication page.

The plugin needs a Last.fm API account: an API key and its shared secret, both
entered as instance settings. Listeners do not enter a password; they approve
the application on Last.fm, and the plugin stores the resulting session key.

## Requirements

- Rust 1.99 or newer, with the `wasm32-wasip2` target. The included
  `rust-toolchain.toml` pins both; `rustup toolchain install` fetches them.
- A Last.fm API account with an API key and shared secret. The callback URL of
  the API account is not used: the server passes its own link callback to the
  approval page.

## Build

```console
cargo build --release --locked --target wasm32-wasip2
```

The component lands at
`target/wasm32-wasip2/release/hearthsound_plugin_lastfm.wasm`.

## Check and pack

Install the plugin CLI from the SDK repository:

```console
cargo install --locked --git https://github.com/hearthsound/plugin-sdk --tag v0.8.0 hearthsound-plugin-cli
```

Then validate the manifest and the component:

```console
hsplugin check
```

It prints `ok: app.hearthsound.lastfm 0.3.0 (provides scrobble, discovery)` on
success.

Finally, build the archive you install on a server:

```console
hsplugin pack --out-dir dist
```

`dist/app.hearthsound.lastfm-0.3.0.hsplugin` contains the manifest and the
component.

## Tests

The signature, parameter, URL and mapping logic runs on the host target, so its
unit tests need no WebAssembly toolchain and no network: response fixtures are
checked into `src/fixtures/`.

```console
cargo test
```

## Configuration

| Instance setting | Default | Meaning |
|---|---|---|
| `apiKey` | none | The application's Last.fm API key. |
| `apiSecret` | none | The shared secret of the same Last.fm API account; used to sign every authenticated call. |
| `baseUrl` | `https://ws.audioscrobbler.com/2.0/` | Base URL of the Last.fm web service. Point it at a test double to keep traffic off Last.fm. |

Both credentials are required. The instance requests a `host-http` rate limit
of 5 requests per second with a burst of 5, which keeps a recommendation
fan-out below Last.fm's published limit.

There is no user-scoped configuration schema: the listener's session key and
user name arrive from the web authentication flow and are stored by the server
as the linked account's config.

## Account linking

`get-link-method` reports `browser`. `begin-link` returns
`https://www.last.fm/api/auth/?api_key=<key>&cb=<callback>`, where the callback
is the server's link callback percent-encoded. Last.fm sends the listener back
with a `token` query parameter; `complete-link` exchanges that token through the
signed `auth.getSession` method and stores the resulting session key and user
name. A `config` link attempt is refused with an `invalid-config` provider
error, because Last.fm accounts never receive a password.

## Scrobbling

- `get-limits` reports a batch of 50 listens, at least 200 ms between calls to
  the service, and feedback support.
- `now-playing` sends `track.updateNowPlaying` with the artist, title, album,
  length in seconds and track number.
- `submit-listens` sends batched `track.scrobble` calls with `artist[i]`,
  `track[i]`, `timestamp[i]`, and `album[i]` and `trackNumber[i]` when known.
  More than 50 listens become several calls.
- `send-feedback` sends `track.love` for a love. Last.fm has no dislike state,
  so a hate and a clear both send `track.unlove`.

A `track.scrobble` answer is inspected before it is believed: Last.fm accepts a
batch and still ignores single listens, so an answer that ignored any listen
fails the batch with `not-found`, which makes the server re-send it one listen
at a time and park only the refused ones. The reason codes of the ignored
listens are written to the plugin log.

Every authenticated call carries the linked account's session key as `sk` and
the shared secret's MD5 signature.

## Discovery

- `similar-tracks` reads `track.getSimilar` for the seed's primary artist and
  title.
- `similar-artists` reads `artist.getSimilar`.
- `artist-top-tracks` reads `artist.getTopTracks`.
- `recommended-tracks` reads the listener's top 3 artists of the last month
  (`user.getTopArtists`), 3 similar artists of each, and 3 top tracks of each
  similar artist, interleaved round-robin and cut to the requested limit.
- `playlists` returns an empty list: Last.fm generates no playlists for the
  plugin to import.

Discovery calls are unsigned and carry only the API key. Every MusicBrainz id
Last.fm reports is passed on as an `mb-recording`, `mb-release` or `mb-artist`
id pair, and similarity listings pass their match score through as the
suggestion's score.

## Notes

- Last.fm signs a call by sorting its parameters, concatenating each
  `<name><value>` pair, appending the shared secret and hashing the result with
  MD5. The `format` and `callback` parameters are excluded. The plugin sends the
  digest as `api_sig` and always asks for JSON.
- Last.fm reports a failed call as an `error` code and a `message` in a JSON
  body, often under an HTTP error status, so the body is inspected before the
  status. Authentication errors become `unauthorized`, an unknown user becomes
  `not-found`, the rate limit error becomes `rate-limited`, and the rest become
  `unavailable`.
- Last.fm is inconsistent about numeric fields: durations are numbers on one
  method and quoted strings on another, and match scores vary the same way. The
  response types accept both.
- The plugin has no key-value state: the session key lives in the server's
  linked-account store, and every discovery listing is read on demand.
- A batch of listens must be all or nothing at the call boundary: the server
  retries a failed delivery, and Last.fm de-duplicates a listen by artist,
  title and timestamp, so a retried batch does not double-count.

## Layout

| Path | Contents |
|---|---|
| `Cargo.toml` | Crate metadata and the SDK dependency. |
| `src/lib.rs` | The plugin: configuration, lifecycle and the provider interfaces. |
| `src/api.rs` | The HTTP client: calls, error decoding and response parsing. |
| `src/lastfm.rs` | Serde types for Last.fm responses. |
| `src/link.rs` | The approval URL, callback token and session exchange. |
| `src/map.rs` | Last.fm records to discovery records. |
| `src/signature.rs` | Last.fm request signing. |
| `src/url.rs` | URL construction and percent encoding. |
| `src/discovery.rs` | Recommendation planning and its similarity source. |
| `src/scrobble.rs` | Listen parameter construction, batching and account config. |
| `src/fixtures/` | Offline response fixtures for the unit tests. |
| `manifest.json` | The plugin manifest the server reads. |

## License

Licensed under either of Apache License, Version 2.0 or MIT license at your
option.
