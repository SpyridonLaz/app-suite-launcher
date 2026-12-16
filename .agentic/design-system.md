# Design system

<!-- Run /ui-system to fill this fully (kit, tokens, component registry, UX rules, build protocol). -->

## Direction
Dark-mode-first, flat, technical — modelled on the ArtCraft Launcher screenshot the user shared (2026-12-12): near-black background, thin 1px borders, square corners, uppercase letter-spaced labels and buttons, monospace version numbers, each app's own colour used only for its name accent and "latest" version. Own name and logo; none of ArtCraft's brand.

## Type
Same faces and sizes as ArtCraft Launcher 0.20.8 (user, 2026-12-13: "the fonts are not the same, I want them to be the same"). Bundled in `crates/ui/assets/fonts/` with their OFL-1.1 licences; weights set through the variable-font axes (`theme::font_definitions`).
- Body: Inter 400 (14px), medium 500 for buttons, semibold 600.
- Display (app names 22px on cards, wordmark, headings): Archivo wght 620, wdth 118, tracked −0.03em.
- Labels / badges / versions / links: Geist Mono 500, 11px upper case, +0.15em (`theme::caps`). Button labels: Geist Mono 700, 11px, +0.12em (`theme::button_caps`).

## Tokens
ArtCraft Launcher 0.20.8's dark palette, values in `crates/ui/src/theme.rs`: `BG` #121316 (canvas, cards, dialogs) · `SUNKEN` #060607 (badges, fields, hovered controls) · ink #F2F1EE as `TEXT`, and at alpha 153 / 97 / 38 / 102 as `TEXT_MUTED` / `TEXT_FAINT` / `BORDER` / `BORDER_STRONG` · `TEXT_STRONG` white · `ACCENT` #2D81FF / `ACCENT_INK` #74AAFF · `BADGE_UPDATE` #FFC14D · `DANGER` #FF6259 · `GOOD` #3FD6B8 · `app-color` per app from the catalog. Never hardcode colours in widgets.

## Patterns
- **Title bar (custom, no Windows frame):** FORGE wordmark (the icon's F painted, white with a blue middle arm, + "ORGE" in the display face; `view.rs` → `wordmark`) │ LAUNCHER · vX.Y.Z … sign-in │ ⚙ settings │ minimize · maximize/restore · close (red on hover). Drag to move, double-click to maximize, 6px window edges resize.
- **Settings dialog:** only an UPDATES box: launcher version, last-check note, CHECK FOR UPDATES, UPDATE TO X when one is offered, DONE. No other ArtCraft settings (user, 2026-12-13).
- **Hover motion:** every hover is a fade (`theme::HOVER_FADE` 0.16 s): buttons fill/brighten, icon buttons fill, list rows fill + app-colour bar on the left. Cards, exactly as ArtCraft 0.20.8 (`theme::CARD_FADE` 0.3 s): a 5% wash of the app colour, a 2px app-colour rule wiping in from the left along the top, the icon rising 4px over a soft black shadow. **No card lift and no coloured glow** (user, 2026-12-13). Buttons: primary solid white dimming to 80% on hover; secondary outlined, inverting to white on hover. Progress bars glide to new values.
- **Footer:** last message on the left; "CHECKED N MIN AGO · USING GITHUB" on the right.
- **Update banner:** "UPDATE" chip · "Launcher X is available." · WHAT'S NEW ↗ · UPDATE AND RESTART · ✕.
- **Toolbar:** refresh · UPDATE ALL (n) · Search apps · grid/list toggle.
- **List row:** icon · name (accent) + tagline · status badge · `installed → latest` · date · publisher · OPEN / UPDATE / INSTALL · ⋯. Progress state replaces the buttons: "Installing…" / "Waiting for another app…" + thin progress bar + ✕.
- **Grid card (as ArtCraft):** edge-to-edge grid sharing 1px lines, columns of ≥320px, 280px tall, 40px strip, 20px padding. Top strip: version in the app colour (`V0.1.0`, `0.1.0 → 0.2.0` with only the new one coloured) · GITHUB ↗. Body: 56px icon · name in the display face · BY PUBLISHER badge under the name (accent ink on sunken) · tagline · status badge (not for plain Installed) · Last updated. OPEN / UPDATE / INSTALL + ⋯ pinned to the bottom. Each card's own colour drives version, icon, wash and top rule; an app that isn't installed is grey until hovered.
- **⋯ menu (as ArtCraft):** Choose version · Release notes · Reinstall · Open · Launch options… · Show in Explorer │ Uninstall… (red, confirm dialog) │ Website · GitHub repository · All releases │ Pin to top / Unpin │ Hide App / Show App. Items that need an installed app or an idle row are disabled, not removed.
- **App names:** a one-word CamelCase name shows its last word in the app colour (`Bit` white, `Burrow` in the app colour; `theme::app_name`), in the list, cards, details and the install dialog. Names with spaces stay one colour.
- **Open + Update (as ArtCraft):** with an update available, two buttons side by side with a 1px seam: OPEN 0.62.0 outlined (tooltip "Open 0.62.0 without updating. 0.63.0 stays available.") and UPDATE solid, the only highlighted one (tooltip "Install 0.63.0, replacing 0.62.0."). Under 300px of action width the Open half says just OPEN.
- **Install-folder dialog (as ArtCraft):** modal, no title bar: app name (two-tone, 30px) · INSTALL FOLDER caps · "Install folder" · path field (sunken) · "Apps are placed inside this folder." + "<Name> <version> goes in <path>" · BROWSE… / USE DEFAULT · INSTALL (solid) / CANCEL. A relative path shows a red hint and disables INSTALL.
- **Markers:** PINNED / HIDDEN in small caps after the name; hidden rows faded (opacity 0.45, scoped per row) when the toolbar's HIDDEN (n) toggle is on.
- **Icons:** drawn as vector shapes (`crates/ui/src/icons.rs`) — egui's built-in fonts have no ⟳ ☰ ▦ ⋯ ✕ ↗ glyphs.
- Screenshots of the mock: `docs/screenshots/`.

## Target devices
Windows 10/11 desktop, 1280px+ wide window, resizable; DPI scaling 100–200%.

## Avoid
ArtCraft names, logos and icons (brand licence); font files without their OFL licence beside them; rounded "web app" look; colour used for anything but status and app accent.
