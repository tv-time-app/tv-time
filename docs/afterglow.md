# Afterglow

Airlume opens on a six-week TV calendar. The horizontal navigation separates Calendar, Library, Unwatched and Downloads. Search opens online discovery, the circular arrows open sync and backups, and sliders open settings. The wordmark returns to the current month.

## Type and color

The app embeds Vercel Geist Regular, SemiBold and Bold with Geist Mono Regular. Headings use 32, 26 and 22 px. Episode names use 16 px, controls use 14 px and dates and episode codes use 12 px Mono. Keep a visible label for important actions and a tooltip for compact tools.

| Role | Light value | Use |
| --- | --- | --- |
| Paper | #F4F2EE | Window background |
| Card | #FFFFFF | Schedule, panels and navigation |
| Ink | #1A1817 | Primary type and icons |
| Stone | #6B655F | Secondary labels |
| Control | #EAE7E2 | Inputs and selected navigation |
| Fire | #C74319 | Today or primary action |
| Lagoon | #246A5A | Confirmed progress |
| Iris, blue, lagoon, ochre | #7461B0, #3D6696, #246A5A, #A46923 | Series markers |

The design library defines light and dark tokens. This release implements the light theme. Use a check in addition to color for watched episodes. Opening a date exposes the complete episode list with its statuses. Images are optional. The original sunset illustration and six vector prints require no network.

## Layout

Use a 4 px spacing grid, 32 px desktop margins, 24 px section spacing, 28 px card radii and 20 px poster corners. The toolbar is 72 px high. At 1100 px and above, a 320 px upcoming column keeps the next scheduled episode and four later entries visible. Day and series details take its place. Narrow windows collapse secondary information and keep calendar totals actionable. The minimum supported window is 820 × 590.

The Rust implementation lives in `src/view.rs`, `src/view/schedule.rs`, `src/view/gallery.rs` and `src/view/connections.rs`. Run the UI tests at both window sizes after changing type metrics, paddings or title lengths. Keep real account data out of visual fixtures.
