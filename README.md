# TV Time

A local TV calendar for macOS, Windows and Linux, written in Rust with Iced. The [DuckieTV](https://github.com/SchizoDuckie/DuckieTV) calendar and episode workflows inspired this independent implementation. Download the [latest release](https://github.com/tv-time-app/tv-time/releases/latest) for Apple silicon, Windows x64 or Linux x86_64. On macOS 26 and later, the toolbar uses native Liquid Glass. Other systems use the same layout with Iced controls.

## Run

Install Rust through rustup. Run `cargo run --locked` from the app directory. The workspace pins its toolchain. Use `TV_TIME_DATA_DIR` for an isolated library. TV Time locks its data folder while open, stores a versioned JSON file there and saves changes atomically. Treat that directory and exported backups as private.

- **First run** lets you select multiple shows before saving. Choose **Skip for now** for a clean calendar.
- **Calendar** opens on the current month. Click the month title to jump to another month or return to today. Switch between Month and Week. Use the arrow controls to move one period at a time. Filter shows at the top right. The date card and its bulk watch action respect this filter. Select a date to see its episodes. Hover over an episode for details or use its separate watched control. Settings → Calendar options includes the monthly unwatched list.
- **Library** shows the saved count alongside the title. Search locally with Command-F or Ctrl-F. Choose All, To watch or Up to date. A show counts as watched when all eligible aired episodes have been watched. Future episodes do not change that status. Sort and switch between posters and lists in Settings → Library & metadata.
- **Discover** searches 320 ms after you pause typing. Press Enter to search immediately. Press Command-K or Ctrl-K to open it. Catalog data comes from TVmaze or Trakt. Original poster artwork loads on demand. Weekly movie chart posters use MetaHub with IMDb identifiers. Click Discover or press Escape to return from the chart. A neutral placeholder remains when a poster cannot be loaded.
- **Library and Discover** group search and the genre filter on the top right. Hover over the toolbar icons for labels. Choose **All genres** to clear it. Scroll toward the bottom to load more available shows automatically.
- **Settings** opens over the current screen. Choose Light, Dark or System, configure metadata refresh, change the interface language or adjust desktop alerts. Close with Escape or click outside. Local watch history and schedules work offline.

## Trakt and backups

Open **Settings → Sync & backups**. Select Connect Trakt and enter the displayed code in your browser. Each user authorizes their own account. Only the public application ID is bundled. You can also set `TV_TIME_TRAKT_CLIENT_ID`. Never enter a client secret. The desktop preview stores sessions through the operating system credential store. This source distribution contains no shared Trakt credentials.

Review sync compares watched episodes and collection records. Choose local application or explicitly send missing marks to Trakt. The default merge is additive. Review removals compares against a prior checkpoint. Inspect each removal before applying it. Removing a watched episode from Trakt can clear every recorded play. Full play counts and all Trakt lists are outside this preview.

Import previews legacy JSON with TVDB or Trakt identifiers. A Trakt-based lookup needs a public client ID. Examine every skipped item and keep the original file. Legacy settings and credentials are not restored wholesale. A TV Time restore replaces the library after review. A recovery copy precedes application. Native exports omit live transfer links, passwords and account tokens.

Automatic copies are off by default. Daily, weekly and monthly schedules write the first available snapshot of each local calendar period while the app is running. These copies remain under `Recovery/Scheduled` until removed.

Hover over a show to add it or open its existing card, mark aired episodes watched with confirmation, or search for torrents. A watch request adds an unsaved show first. Searching alone leaves the library unchanged. The Settings gear sits beside the window controls.

Use the filmstrip button in Discover to switch between Shows and Movies. Hover over a movie poster to toggle watched or search all torrent sources for its title. Movie marks stay in the local profile in `movies.json`, separate from TV backups and Trakt.

## Show card

Open a show from a day or your library. Choose **All seasons** or a season, then confirm **Mark all watched** or **Mark season watched** to update aired episodes. Existing watched dates are preserved. Use the individual **Watched** and **Downloaded** controls to change one episode. Refresh keeps your season selection. **Details** holds the show description, specials, visibility, advanced actions and removal confirmation.

## Downloads

Select the download arrow beside Refresh for a complete series or season pack. The arrow on an episode opens a search for just that episode. Opening the dialog searches all supported public sources and configured Torznab feeds concurrently. This shares the query with multiple providers. Select a single provider in the dialog to narrow subsequent searches. Results show the source, size and seeder count. Matching magnet hashes keep the highest-seeded listing, with preference for a hash-verified publisher enclosure from the free film catalog. Changing the source or scope runs a new search. Press Return after editing a query.

### Built-in downloads

To search without adding anything to your library, open **Downloads → Open downloads → Find a file**. Choose **WebTorrent · Free films** to search the [public film catalog](https://webtorrent.io/free-torrents) locally. The catalog supplies links and hashes only. TV Time uses its own Rust engine for the transfer. An exact title with a pinned torrent takes priority in Auto download. The catalog does not publish seeder counts or file sizes, so a minimum seeder count or size constraint will exclude it.

**Auto download** ranks seeded matches by title, scope and seeder count, respects quality and size filters, and tries up to four results if metadata is unavailable, no matching video is found or peers fail before the first verified bytes arrive. Backup listings stay in memory only for the current session. Pausing or manually retrying a job clears its backup listings. It skips samples and extras. When results are ambiguous, choose a row to inspect the source and select video files yourself. The external-open, magnet and save icons remain available.

The [TV Time engine](https://github.com/tv-time-app/tv-time-core) is compiled into the app. BitTorrent peers and trackers can see your IP address. Download only material you are allowed to share. Torznab results use tracker-only discovery. Public magnets can use DHT. Some private peers decline magnet metadata. Choose a source with a direct enclosure in that case.

Click the toolbar download icon for quick controls. **Clear done** clears completed entries and keeps files. **Open downloads** shows progress, queue priority, pause, retry, verification, folder reveal and playback. The Play action opens the largest selected video with your default player. Choose **Options** for destination, KiB/s limits and optional seeding of complete torrents. Each torrent gets a folder named after its hash. Removing a job leaves files intact. Minimize to keep transfers running. After quitting, unfinished work is rechecked next time the app opens. Completion sets downloaded flags only for matched episodes. Enable transfer alerts in Desktop & alerts for system notifications.

The local SQLite queue contains metadata and may contain private tracker addresses. Do not share it. The engine supports BitTorrent v1, v2 and hybrid metadata with TCP and outbound uTP connections. Seeding uses TCP. When only a v1 identity is available for a hybrid magnet, verification can be limited to v1.

**Stream** plays the primary selected video as it downloads. TV Time assigns the video boundaries to responsive peers and retries missing pieces first. Playback begins after the first video piece passes verification. It serves verified ranges over a temporary loopback URL. Supported players include VLC, IINA, mpv and FFplay in standard installation locations. The browser is the fallback. Playback depends on peer availability, file format and player codec support. Missing pieces can stall playback. Pause, remove or choose **Stop stream** to revoke the local URL. Keep TV Time running while watching.

### Optional external clients

Open **Settings → Downloads → External client**. Profiles include Transmission, qBittorrent, aria2, Deluge, rTorrent, µTorrent, BiglyBT, KTorrent, tTorrent and Tixati. Capabilities vary. Use HTTPS outside loopback. Save connection details in the operating system credential store. Linked jobs can mark episodes downloaded on completion. Queue controls act on the connected client.

In **Search indexer**, choose a supported legacy source or configure Torznab or Jackett. The default is a blank Torznab configuration. Choosing a public source shares your search with that provider. Submit the indexer search explicitly. Select **Save .torrent** to save verified metadata or send the result to a client. For magnet links, the app can look up the info hash through iTorrents. Private indexer results require confirmation before that lookup. If a provider refuses app access, try **Open in browser** where available. In a failed Finder search, use **Open .torrent…** to review a local file and confirm which videos to download. See the [source checks](docs/source-checks.md) for tested providers and limitations. Source checks reject untrusted targets and mismatched metadata. Use only content you have permission to download.

Per-show rules support naming, numbering, size, quality, keyword and seeder filters, plus destination options where supported. Automatic matching is opt-in. Check the preview before enabling it.

## Playback

**1337x + Knaben** tries the direct provider first. On failure, the search term goes to [Knaben](https://knaben.org/api/v2/) with a 1337x filter. TV Time accepts only 1337x entries whose hash matches their magnet. These results are labeled **1337x via Knaben**.

If a provider refuses direct searches, select **Configure feed** in the failed search or open **More options → Search indexer**. For ETag, iDope, Uindex, TorrentDownloads and 1337x you can enter a Torznab endpoint and optional key. Use HTTPS or local HTTP and put the key in its separate field. An active feed replaces direct search for that source, including in All sources. A feed error never retries that source publicly. To search privately, select just that source before submitting a query in Find a file. **Save feed** stores the connection in the system credential store. **Load feed** enables it in another session. Clear the URL to switch back to direct search or choose **Forget feed** to remove its saved credentials.

Open playback on an episode to link a local file and select a player. Video Station requires a compatible Synology server. Mounted files work through the local picker. Optional subtitle search uses an OpenSubtitles key entered in the app or supplied as `TV_TIME_OPENSUBTITLES_API_KEY`.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
ICED_TEST_BACKEND=tiny-skia cargo test --locked --workspace
```

Set `TV_TIME_SCREENSHOTS` to an empty folder for synthetic Iced view renders. The ignored live tests have distinct prerequisites. Run individually, for example `cargo test --locked follow_watch_restart_remove -- --ignored`. The transfer test must use a disposable client. The signed-in Trakt test reads private data and needs a fresh, private `TV_TIME_REVIEW_DIR`. See the [audit and implementation plan](docs/implementation-plan.md) and [interface guide](docs/monochrome.md).

## License and credits

Original source and application icons are [MIT licensed](LICENSE). The bundled [Vercel Geist and Geist Mono v1.10.0](https://github.com/vercel/geist-font/releases/tag/v1.10.0) fonts are distributed under the [SIL Open Font License](assets/OFL.txt). [TVmaze](https://www.tvmaze.com/api) supplies TV data under CC BY-SA. [Trakt](https://trakt.tv/) data and provider artwork remain subject to their respective terms. The source license does not cover provider content. No DuckieTV source or assets are bundled.

### Calendar wallpapers

Calendar rotates through library shows every minute and prioritizes the selected series. Settings → Appearance controls rotation and intensity. Set intensity to zero to keep posters without wallpaper. The new 34% default replaces the previous flat default on upgrade.

For TMDB backdrops, launch with your own TMDB API read token in `TV_TIME_TMDB_READ_TOKEN`. TV Time looks up shows by TVDB ID, caches landscape artwork locally and falls back to Trakt artwork or TVmaze when needed. This product uses the TMDB API but is not endorsed or certified by TMDB.

Discover opens on trending shows with a configured Trakt client ID. Without one it uses TVmaze. The filmstrip button toggles the movie chart.

### Updates and downloads

Settings → About checks GitHub for a stable release at startup and daily. Automatic installation is opt-in. TV Time checks the Ed25519 signature over the version, platform archive name and SHA-256 before installing. Reopen the app to finish. Keep TV Time in a writable location. Linux AppImages from 0.8.0 onward update the signed image in place and keep its existing filename. Replace older AppImages manually once. The portable Linux archive updates the extracted executable. The app signature for macOS is ad hoc and the Windows binary is unsigned.
