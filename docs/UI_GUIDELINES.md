# Recbird UI Guidelines

All UI work in `src/` must follow the design tokens and component primitives defined in:
- `src/styles/tokens.css`
- `src/components/ui/`

## Rules
1. **Use CSS variables from `tokens.css`** — no raw hex/rgb colors in components.
2. **Use `src/components/ui/` primitives** — never use native `<select>` or `<input type="checkbox">` where `Select` or `Switch` belongs.
3. **One unified app icon** — `src-tauri/icons/icon.png` (and `.ico`) and `public/recbird-icon.png` must remain identical.
4. **Banned patterns** — no gradients, glows, neon, colored shadows, glassmorphism, emoji, oversized radii, decorative animation, card-inside-card, or all-caps headings.
5. **Contrast & sizing** — control height `32px`, radius `4px` for controls and `8px` for panels, tabular numerals (`tabular-nums`) for timers and stats, and ≥ 4.5:1 text contrast in both light and dark themes.
6. **Window shell** — minimum `960×640`, default `1100×720`, 200px sidebar, fixed bottom action bar on Record.
