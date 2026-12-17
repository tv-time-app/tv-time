# TV Time source and playback checks

## December 17, 2026

The fixed Ubuntu search returned the following raw results from this network. Counts change over time. The app filters and merges results before displaying them.

| Provider | Observation |
| --- | --- |
| theRARBG | The JSON feed returned 42 rows. The selected 24.04.1 listing matched [Ubuntu’s archived torrent](https://old-releases.ubuntu.com/releases/24.04.1/ubuntu-24.04.1-desktop-amd64.iso.torrent) by info hash. |
| LimeTorrents | Intermittent connection timeouts. A successful run returned 40 rows. The app now allows one retry after a stalled request at the same origin. |
| Knaben, The Pirate Bay, FileMood and Nyaa | Returned 50, 30, 20 and 1 rows respectively. The combined search resolved and verified Ubuntu 26.04 metadata through FileMood. FileMood also returned HTTP 429 on a later run. |
| ShowRSS | The episode catalog responded without a match for Ubuntu S01E01. |
| 1337x | HTTP 403 on direct requests. The [Knaben API](https://knaben.org/api/v2/) returned one 1337x-tagged listing with a matching magnet hash. |
| ETag, TorrentDownloads and Uindex | Direct HTTPS search returned HTTP 403. [Uindex](https://uindex.org/register.php) offers Torznab for users with access. |
| WebTorrent · Free films | Big Buck Bunny matched the catalog magnet and publisher torrent. The native player handoff and complete transfer were exercised on macOS. |
| iDope | Connection failed. |
| KATws | Retired and excluded from live searches. |

Use the browser action when available. After a failed Finder search, **Open .torrent…** brings a local torrent into the file picker. The app waits for confirmation before contacting peers. For private feeds, configure Torznab directly. The five per-source Torznab overrides were exercised with separate local test runs through search, credential isolation, fallback, file integrity checks and episode state updates. The tests did not use personal feeds or third-party credentials.

### Live desktop playback

In an isolated macOS profile with an empty output directory, open **Downloads → Open downloads → Find a file**, select **WebTorrent · Free films**, search **Big Buck Bunny**, press **Auto download** and then **Stream**. This contacts public peers. The source is the [WebTorrent film catalog](https://webtorrent.io/free-torrents). Film credit © 2008 Blender Foundation / [www.bigbuckbunny.org](https://peach.blender.org/about/).

- The publisher torrent has info hash `dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c`. A separate All sources search picked the same torrent first among 72 results.
- The app selected the 276,134,947-byte MP4. The real swarm test used the production engine with seeding off. Initial runs exposed a silent peer holding the first piece and a response timeout when the player stopped reading. Both fixes were exercised on a fresh transfer.
- The app launched FFplay. A second, independent FFmpeg decoder read TV Time's loopback stream while downloading. The first 24 decoded frames matched the finished file, and the complete decode reached frame 19,036 without a decoder error. The full HTTP body and file shared SHA-256 `ae51005850b0ff757fe60c3dd7a12d754d3cd2397d87d939b55235e457f97658`.
- An independent SHA-1 check matched all 1,054 pieces covering the video, including shared boundaries. The test used a dummy audio output. FFplay dropped display frames in its original large window. Two headless FFplay checks of seconds 470–510 reported zero drops, one reading from disk and one reading the HTTP stream. A 960×540 window over the same stream dropped 16 frames in 24 seconds. The macOS FFplay fallback now starts at that size and remains resizable. It did not evaluate audible playback or other operating systems.

### Reproduce

Run from the app directory. The first two commands use controlled local data. The second requires FFmpeg and opens a player. The remaining commands make public metadata requests. Leave QA_ISOLATED_QBIT unset for the metadata-only check.

```sh
cargo test --locked download_e2e
cargo test --locked auto_download_stream_and_decode -- --ignored --nocapture
cargo test --locked live_free_film_all_sources_selects_publisher -- --ignored --nocapture
cargo test --locked live_source_availability -- --ignored --nocapture
cargo test --locked live_rarbg_ubuntu_metadata -- --ignored --nocapture
cargo test --locked ubuntu_search_save_and_handoff -- --ignored --nocapture
```

The app tests exercise an unavailable enclosure, a valid torrent with no peers, automatic fallback, manual selection, first-frame decoding before completion, full decoded video comparison, stopping playback and stored episode state. They use generated silent video or synthetic bytes. A separate macOS window check used an isolated profile and an independent loopback tracker and peer. Public provider results were checked separately from the controlled video transfer.

## Earlier checks for TV Time 0.3.1

These results reflect one network on December 16, 2026. A successful search alone does not verify an individual file.

| Source | Live result |
| --- | --- |
| Knaben and The Pirate Bay | Both returned results for Ubuntu. Each saved a verified 501,267-byte torrent file. |
| FileMood, LimeTorrents and Nyaa | Returned 20, 40 and 1 results respectively. File saving from these sources was not tested live. |
| ShowRSS | Recognized the episode search and returned no matches for the synthetic title Ubuntu S01E01. |
| 1337x, ETag, TorrentDownloads and Uindex | Refused direct access with HTTP 403. Try the browser action or another source. |
| theRARBG | Requires JavaScript. Use the browser action. |
| iDope | Could not connect from the test network. |
| KATws | Disabled because the legacy domain is parked. |

The live check used the [Ubuntu 26.04 desktop image](https://releases.ubuntu.com/26.04/) and compared the saved metadata against its known info hash. It supplied a temporary destination in place of the macOS file dialog. An isolated qBittorrent instance accepted the metadata, listed the ISO and removed the job without downloading the image or contacting public peers.

A separate local Torznab fixture sent a private torrent to aria2. The test started with an empty destination, downloaded a small file from a local web seed and compared the bytes. The disposable client checks also exercised Transmission.

## Repeat the checks

The first command prints per-source availability. It can pass even when individual providers are offline. The second needs Docker and makes live Ubuntu queries from the host. The clients run without external networking.

```sh
cargo test --locked live_source_availability -- --ignored --nocapture
python3 scripts/check-transfers.py --distro alpine --live-ubuntu
```
