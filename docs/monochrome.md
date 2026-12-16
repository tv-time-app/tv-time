# TV Time desktop interface

[Editable design reference](https://kite.new/p/te98ffyma8dws7em?page=84033ee9-8fdb-4810-8cdd-e16f580bf87c)

## Navigation

On macOS, draw behind the transparent title bar and keep the system window buttons. Keep search on the left, Calendar, Library and Discover centered, and page actions plus Settings on the right. Use a flat 48-point bar. Only the active tab has a filled capsule. Keep Settings as a text button. Omit a second gallery heading. Use the full window width even when the inspector is visible. Leave open space for dragging. The main window has no permanent sidebar. On other desktops, keep the operating system frame.

Use a single centered Settings dialog with a section list on the left and one scrollable pane on the right. Opening preferences preserves the current tab, date and inspector. Escape, Close and a click outside dismiss the dialog. Use Command-comma or Ctrl-comma to open it. Trakt and backups live under Sync & backups.

## Calendar and library

- Display four to six weeks as needed. Use the device time zone and respect the selected week start. Give the current date a filled circle. Use thin dividers for day boundaries. Highlight only the hovered date, episode or watch control in both Month and Week. Keep today visible while hovering elsewhere. A check indicates watched episodes. Open the inspector to see every item on a crowded day.
- At smaller sizes, show a count in place of clipped listings. Allow independent scrolling in week columns. Use aligned slots with one line each for show, episode and time. Keep the caption slot even if the episode is unnamed. Reveal full titles on hover. Keep week and month navigation accessible with a detail inspector open.
- In Library, show the total saved count in the watch filter tooltip. Group the genre and status icons on the right. Keep the local filter on the left. Count eligible aired episodes for the filter. Upcoming-only shows are included in All shows.
- Use the same genre icon in Discover. Keep each tab’s filters independent. Search as the user types and show more titles as the bottom of the grid approaches.
- Use one inset right-hand card for dates, month navigation and shows. Keep the header and scope controls fixed. Scroll only the list. Preserve the current selection when dismissing torrent search.
- Preserve the provider's poster colors. Keep the slot neutral until artwork exists, including offline, missing, disabled and failed requests. Leave titles and progress visible below the slot. Never replace existing data with a full loading screen.
- Keep backgrounds flat by default. If enabled, use low-opacity show artwork. Loading shapes use a static gradient to avoid continuous redraws and unsolicited motion.

## Visual tokens

| Role | Dark | Light |
| --- | --- | --- |
| Window | #101010 | #F8F8F8 |
| Dialog | #171717 | #F8F8F8 |
| Card | #212121 | #FFFFFF |
| Control | #2C2C2C | #E8E8E8 |
| Text | #FAFAFA | #131313 |
| Secondary text | #B0B0B0 | #606060 |

Use Geist Regular for copy, Semibold for controls and Bold for headings. Use Geist Mono for counters and episode codes. Check the 820 × 590 minimum, wide desktops, zoom changes, dark and light mode and a system appearance switch.
