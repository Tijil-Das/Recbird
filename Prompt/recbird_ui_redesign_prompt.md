# Recbird UI rebuild brief

Rebuild the whole interface to the standard of a mature desktop app (think VS Code, Linear, Windows 11 Settings). Keep Tauri: it renders with WebView2 (Chromium), so poor design comes from the CSS and components, not the framework. Do not switch to Electron. Do not change the recording engine or break any existing feature.

## 0. Process
1. List every current setting and state first. Nothing may be lost.
2. Build design tokens and a component library before any screen.
3. Show me screenshots of the Record page in dark and light for approval before doing other pages.

## 1. Problems in the current UI
- One long scrolling page; Start and status get lost.
- Window list is a scroll box inside a scrolling page, with tiny unreadable thumbnails and truncated titles and details.
- Boxes within boxes, heavy rounding, large gaps in some places and crowding in others, two columns of unequal height.
- Native-looking selects and checkboxes; checkboxes used where switches belong.
- Grey text too faint to read, especially descriptions and disabled rows.
- Technical clutter: PID, percentage, encoder MFT name, build hash in the sidebar.
- Confusing options: preset says "High" (should match Low / Medium / Best), "Custom bitrate" conflicts with constant-quality encoding, disabled rows take up space.

## 2. Principles
Clear hierarchy (one primary action per screen), alignment to one grid, proximity for grouping, progressive disclosure, visible system status, consistency, restraint. Plain words. Every control does something.

**Banned:** gradients, glows, neon, coloured shadows, glassmorphism, emoji, oversized radii, decorative animation, card-inside-card, all-caps headings.

## 3. Design tokens (CSS variables; no raw values in components)
- Font: "Segoe UI Variable", "Segoe UI", sans-serif. Sizes/line heights: 12/16 captions, 14/20 body and labels, 18/24 section titles, 20/28 page title. Weights 400 and 600. Tabular numbers for timers and stats.
- Spacing: 4, 8, 12, 16, 24, 32.
- Radius: 4 controls, 8 panels.
- Dark: background #1B1B1C, surface #232325, raised #2C2C2F, border #38383C, text #F2F2F3, secondary #B4B4BA.
- Light: background #F6F6F7, surface #FFFFFF, border #DEDEE2, text #1A1A1C, secondary #55555C.
- Accent: one flat calm blue (about #3B82F6, adjusted per theme) for selection, focus and switches.
- Red is reserved for record and stop. Amber for warnings only. Flat fills.
- Contrast at least 4.5:1 for text and 3:1 for control boundaries, in both themes. Verify.
- Motion: 100 to 160 ms, opacity and position only; respect reduced motion.

## 4. Components
React, Tailwind and Radix primitives (shadcn/ui may be the base, restyled to the tokens). Lucide icons, 16 px, one stroke weight.
Build: Button (primary, secondary, quiet, record, stop), Switch, Select (custom popover), SegmentedControl, Slider, Input, SettingRow (label and one-line help left, control right), Section, Tooltip, Dialog, Toast, InlineAlert, SourceCard, LevelMeter, ShortcutRecorder. Each needs hover, pressed, focus-visible, disabled and loading states. Control height 32 px.

## 5. Window shell
- Minimum 960x640, default 1100x720, remember size and position.
- Themed title bar matching the app. Keep Windows behaviour: drag, double-click maximize, and Snap Layouts (needs native hit testing in Tauri; evaluate a maintained plugin such as tauri-plugin-frame, or keep the native title bar with matching dark/light mode).
- Sidebar 200 px: Record, Library, Shortcuts, Settings. Version and encoder details go to Settings > About.
- **Fixed bottom action bar** on Record: selected source, summary (e.g. "1080p 60 fps, H.264, app audio"), estimated size per hour, Start button. While recording: red dot, timer, size, dropped frames, Pause, Stop.

## 6. Record page
No nested scroll areas. Two columns at 1100 px and wider, one column below.
- **Source (left, main):** tabs "Window" and "Screen" (replaces the Follow a window checkbox). Search, refresh, "Show hidden windows". Grid of large 16:9 thumbnails (at least 200 px wide) with app icon, two-line title and app name. PID and size in a tooltip. Clear selected state (border and check). "Pick on screen" button. Chromium warning appears once, for the selected source only, with a fix action.
- **Settings (right):** collapsible sections, showing current value in the header:
  - Framing: segmented "Follow size" / "Fixed area"; resize behaviour; keep window from minimizing.
  - Video: quality (Low, Medium, Best), format, codec, show cursor. Advanced: click highlight (hidden when cursor is off), clean text, sharp text (hidden if unsupported, explained in About).
  - Audio: This app, System, Microphone, each with switch, live meter and volume; device picker when on.
  - Output: folder, filename, pause behaviour, sequential naming, recording bar on/off.
Remove Custom bitrate, or replace it with a "Quality vs size" slider under Advanced that maps to the encoder's quality value.

## 7. Other screens
- Library: list or grid with thumbnail, duration, size, date; open, reveal, rename, delete with confirmation; empty state.
- Shortcuts: rows with click-to-record keys, conflict message, reset.
- Settings: General, Appearance (System, Light, Dark), Storage, About and diagnostics.
- Recording bar and tray menu use the same tokens.

## 8. Make it stay fixed
- Tokens in one file; a lint or check that fails on raw colours, arbitrary Tailwind values and native select or checkbox elements.
- A component gallery page (dev only).
- Playwright screenshot tests for each page in both themes at 960x640, 1100x720 and 1920x1080.
- Add `docs/UI_GUIDELINES.md` with these rules; all future UI work must follow it.

## 9. Done means
No clipped or overlapping text at 100, 125, 150 and 200% Windows scaling; Start always visible; full keyboard use with visible focus; loading, empty and error states exist; no layout jumps; existing features verified working. Show before and after screenshots.
