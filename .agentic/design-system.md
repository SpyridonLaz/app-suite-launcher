# Design system

<!-- Run /ui-system to fill this fully (kit, tokens, component registry, UX rules, build protocol). -->

## Direction
Dark-mode-first, flat, technical — modelled on the ArtCraft Launcher screenshot the user shared (2026-12-12): near-black background, thin 1px borders, square corners, uppercase letter-spaced labels and buttons, monospace version numbers, each app's own colour used only for its name accent and "latest" version. Own name and logo; none of ArtCraft's brand.

## Type
- Display / labels: ⚠ TBD (uppercase, wide tracking)
- Body: ⚠ TBD (e.g. Inter, OFL)
- Versions: a monospace (e.g. Geist Mono, OFL)

## Tokens
Names: `bg`, `surface`, `border`, `text`, `text-muted`, `accent` (update/info blue), `badge-update`, `badge-installed`, `app-color` (per app, from catalog). Exact values live in the `ui` crate's theme module ⚠ TBD. Never hardcode colours in widgets.

## Patterns
- **Title bar:** wordmark · "APP SUITE" label · settings · window controls.
- **Update banner:** "UPDATE" chip · "Launcher X is available." · WHAT'S NEW ↗ · UPDATE AND RESTART · ✕.
- **Toolbar:** refresh · UPDATE ALL (n) · Search apps · grid/list toggle.
- **List row:** icon · name (accent) + tagline · status badge · `installed → latest` · date · publisher · OPEN / UPDATE / INSTALL · ⋯. Progress state replaces the buttons: "Installing…" / "Waiting for another app…" + thin progress bar + ✕.
- **Grid card:** same data as a card; cards laid out in explicit rows (not `horizontal_wrapped`).
- **⋯ menu (as ArtCraft):** Choose version · Release notes · Download again · Open · Launch options… · Show in Explorer │ Uninstall… (red, confirm dialog) │ Website · GitHub repository · All releases │ Pin to top / Unpin │ Hide App / Show App. Items that need an installed app or an idle row are disabled, not removed.
- **Markers:** PINNED / HIDDEN in small caps after the name; hidden rows faded (opacity 0.45, scoped per row) when the toolbar's HIDDEN (n) toggle is on.
- **Icons:** drawn as vector shapes (`crates/ui/src/icons.rs`) — egui's built-in fonts have no ⟳ ☰ ▦ ⋯ ✕ ↗ glyphs.
- Screenshots of the mock: `docs/screenshots/`.

## Target devices
Windows 10/11 desktop, 1280px+ wide window, resizable; DPI scaling 100–200%.

## Avoid
ArtCraft names, logos, icons and fonts files copied from their repo without checking licences; rounded "web app" look; colour used for anything but status and app accent.
