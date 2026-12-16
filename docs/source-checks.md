# Source checks for TV Time 0.3.1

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
