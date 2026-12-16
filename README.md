# Airlume

A local TV calendar for macOS, Windows and Linux, written in Rust with Iced. The [DuckieTV](https://github.com/SchizoDuckie/DuckieTV) calendar and episode workflows inspired this independent implementation. The macOS preview is built on Apple silicon. Windows and Linux still need desktop validation.

## Run

Install Rust through rustup. Run `cargo run --locked` from the app directory. The workspace pins its toolchain. Use `AIRLUME_DATA_DIR` for an isolated library. Airlume locks its data folder while open, stores a versioned JSON file there and saves changes atomically. Treat that directory and exported backups as private.

- Click the magnifying glass or press Command-K or Ctrl-K to discover shows. Pick a show to add it. Search the saved library with Command-F or Ctrl-F.
- Select a calendar date for episodes, including overflow. Click the month to jump, use the arrow keys to change months and press Escape to close a panel. Unwatched groups aired episodes in the selected month.
- Select a show in Library to refresh it, inspect seasons, hide it or remove its local history. Settings controls week start, specials, artwork and pairing. With pairing on, watching also sets Downloaded. Clearing Downloaded clears Watched.
- Saved schedules and episode marks work offline. Discovery and metadata refresh use TVmaze or Trakt. Artwork loads on demand. Turn off artwork to use the supplied vector prints.

## Trakt and backups

Open the circular arrows for **Sync & backups**. Use a saved session or enter your own [Trakt public client ID](https://developer.trakt.tv/docs/create-an-app) and authorize in your browser. You can also set `AIRLUME_TRAKT_CLIENT_ID`. Never enter a client secret. The desktop preview stores sessions through the operating system credential store. This source distribution contains no shared Trakt credentials.

Review sync compares watched episodes and collection records. Choose local application or explicitly send missing marks to Trakt. The merge is additive. It does not propagate deletions, preserve multiple plays or sync every Trakt list.

Import previews legacy DuckieTV JSON with TVDB or Trakt identifiers. A Trakt-based lookup needs a public client ID. Examine every skipped item and keep the original file. Legacy settings and credentials are not restored wholesale. A native Airlume restore replaces the library after review. A recovery copy precedes application. Native exports omit live transfer links, passwords and account tokens.

Automatic copies are off by default. Daily, weekly and monthly schedules write the first available snapshot of each local calendar period while the app is running. These copies remain under `Recovery/Scheduled` until removed.

## Downloads

Connect your own Transmission, qBittorrent, aria2 or Deluge client. Use HTTPS outside loopback. Save and load connection settings with the OS credential store. Add a magnet or a torrent file, or link a transfer from an episode. Linked jobs mark an episode downloaded on completion. The queue also shows the client's other jobs. Pause and resume affect that client directly.

Search indexer accepts a user-configured Torznab endpoint with magnet links. Filter by keywords, size and seed count. Optional per-show automation lasts for the session and runs after a one-hour airtime allowance plus the configured delay. Changing source settings disables it. No feed is bundled. Only use material you have permission to download.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
ICED_TEST_BACKEND=tiny-skia cargo test --locked --workspace
```

Set `AIRLUME_SCREENSHOTS` to an empty folder for synthetic Iced view renders. The ignored live tests have distinct prerequisites. Run individually, for example `cargo test --locked follow_watch_restart_remove -- --ignored`. The transfer test must use a disposable client. The signed-in Trakt test reads private data and needs a fresh, private `AIRLUME_REVIEW_DIR`. See the [audit and implementation plan](docs/implementation-plan.md) and [interface guide](docs/afterglow.md).

## License and credits

Original source and illustrations are [MIT licensed](LICENSE). The bundled [Vercel Geist and Geist Mono v1.10.0](https://github.com/vercel/geist-font/releases/tag/v1.10.0) fonts are distributed under the [SIL Open Font License](assets/OFL.txt). [TVmaze](https://www.tvmaze.com/api) supplies TV data under CC BY-SA. [Trakt](https://trakt.tv/) data and provider artwork remain subject to their respective terms. The source license does not cover provider content. No DuckieTV source or assets are bundled.
