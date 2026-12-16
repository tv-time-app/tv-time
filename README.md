# Airlume

An independent TV calendar written in Rust and Iced. The original [DuckieTV](https://github.com/SchizoDuckie/DuckieTV) inspired the calendar, favorites and episode workflow.

## Run locally

Install Rust through rustup and run `cargo run --locked`. The workspace pins its toolchain. The initial desktop preview has been developed on Apple silicon. Windows and Linux builds still need real desktop testing.

- Choose **+** to browse today's US listings or search TVmaze. Select a poster to follow the show.
- Open **Favorites** with the heart. Select a show for episodes, refresh or removal. Removal deletes its local history after confirmation.
- Use the arrow keys to change months or click the month heading to jump to a year and month. Escape closes a panel. Select a day for the episode panel. Use the checkmark view for unwatched episodes this month.
- Press Command-K or Ctrl-K to add a show and Command-F or Ctrl-F to filter favorites. Use Settings to choose the first weekday, turn off show backgrounds, hide specials or make watched and downloaded flags independent. Downloaded is a manual status. This preview does not transfer files.

The library lives in your local application data folder. Set `AIRLUME_DATA_DIR` to try a separate library. Close the app before copying that directory. Saved schedules and tracking work offline. Discovery, artwork and manual refresh contact TVmaze. No Airlume account is required.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo test --locked --workspace -- --include-ignored
```

The last command includes a live provider test using a temporary library. See the [audit and implementation plan](docs/implementation-plan.md) for current limitations and planned migration, sync and client integration work.

## License and data

Original source is [MIT licensed](LICENSE). TV metadata comes from [TVmaze](https://www.tvmaze.com/api) under CC BY-SA. Artwork remains subject to its owners' rights. Provider data and poster images are fetched at runtime and are excluded from the source license. No DuckieTV implementation or assets are bundled.
