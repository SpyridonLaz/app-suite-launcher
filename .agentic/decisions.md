# Decisions

- 2026-12-15 - The grid publisher badge sits under the app name, beside the icon (supersedes "under the icon"). See [grid card layout](design-system.md).
- 2026-12-15 - Every non-catalog change bumps the minor version. See the hard rules in [AGENT.md](AGENT.md).
- 2026-12-15 — Schema 3 supersedes the earlier colour rule. The signed catalog selects repositories. Each app supplies its own optional accent in `launcher-entry.json`. See `docs/app-contract.md` for defaults.

Never re-propose a rejected or superseded idea without new information.

## Open (ask the user; recommendation in brackets)
| Question | Options |
|---|---|
| Launcher self-update trust (risks V-3) | Today: same as app installs — SHA256SUMS from the same GitHub release (integrity, not authenticity). **[Sign the launcher's SHA256SUMS with the catalog Ed25519 key in CI and verify it before swapping]** · accept GitHub release access as the trust root |
| Code signing of launcher (and apps) | **[Defer while private; before going public use Azure Trusted Signing or an OV certificate]** · never sign (SmartScreen warnings) |
| Catalog schema 1 (`docs/app-contract.md` §3) | **[Keep as is; review when the first two real apps are packaged]** |
| Which apps go in the first catalog | list the user's AI-built apps and their repos |
| UI languages | **[English first; strings in one table so Greek can be added]** · English + Greek from v1 |
| 3-month success target | **[Own apps install + update from private repos on the user's PCs]** |
| Default view | **[List view (as in the screenshot), grid toggle]** · grid first |

## Standing
- 2026-12-14 — The catalog holds only what the launcher must decide (which repos, their colour); everything an app says about itself lives in its repo's `launcher-entry.json` and GitHub metadata, read at the release tag. Why: the old catalog duplicated app data and drifted (a repo rename broke installs silently). Same model as Obtainium and the Tauri/Velopack/cargo-dist manifests. Install id = repo name lowercased, so a repo rename changes the install folder.
| Date | Decision | Why |
|---|---|---|
| 2026-12-12 | Launcher + installer/updater (not a bare quick-launcher) | User choice |
| 2026-12-12 | Windows only; apps are packaged exes | User choice |
| 2026-12-14 | Reserve id bitburrow for SpyridonLaz/bitburrow, with bitburrow.exe as its entry point | User-approved launcher onboarding |
| 2026-12-12 | Rust + egui, written from scratch; craft-launcher used only as reference | User choice after seeing craft-launcher is pure Rust/egui (replaces the earlier Tauri pick) |
| 2026-12-12 | Each app publishes to its own GitHub Releases | User choice |
| 2026-12-12 | Catalog file lives in the launcher's own repo | User choice ("catalog file inside the same repo", read as the launcher repo) |
| 2026-12-12 | Catalog is Ed25519-signed; key in an Actions secret | User choice (as ArtCraft) |
| 2026-12-12 | Repos private now; public users later | User choice |
| 2026-12-12 | GitHub device-flow sign-in, token in Windows Credential Manager | User choice |
| 2026-12-12 | Portable `.zip` + `SHA256SUMS.txt`, installed per user under `%LOCALAPPDATA%` | User choice |
| 2026-12-12 | Features: install, auto-update, uninstall, release notes, launcher self-update | User choice |
| 2026-12-12 | Dark UI modelled on the ArtCraft screenshot (list + grid) | User choice |
| 2026-12-12 | One folder, one git repo | User choice |
| 2026-12-12 | Toolchain: rustup (MSVC) + VS 2022 Build Tools | User choice |
| 2026-12-12 | Apps are onboarded with the workspace skill `/launcher-ready`, origin-agnostic (Claude, ChatGPT/Codex, by hand); skill also linked for Codex | User request |
| 2026-12-12 | `docs/app-contract.md` is the single definition of what an app must publish; the skill reads it, the core crate enforces it | One fact, one place |
| 2026-12-12 | Invalid catalog rows are skipped, not fatal; a catalog with no valid rows is rejected; `SHA256SUMS.txt` with any malformed line is rejected whole | Same as craft-launcher; one bad entry shouldn't hide the library, a half-read checksum file mustn't be trusted |
| 2026-12-12 | Catalog public key format: 32 raw bytes as hex (not SPKI PEM) | Simpler; key rotation still needs a launcher release |
| 2026-12-12 | ⋯ menu mirrors ArtCraft Launcher's (items, order, separators) | User showed the ArtCraft menu as the target |
| 2026-12-12 | Pinned/hidden apps and launch arguments are per-user UI state (eframe storage), not catalog data | They are the user's choices, not the publisher's |
| 2026-12-13 | Sign-in is optional: signed out = public repos only, signed in = also the private repos that account can read | User choice (launcher is public) |
| 2026-12-13 | Launcher repo is public | User choice; scanned for secrets first, build paths remapped out of the exe |
| 2026-12-13 | Device-flow client ID comes from build env `APP_SUITE_GITHUB_CLIENT_ID` (repo variable in CI); builds without it can't sign in but work signed out | Client ID is public; no secret in the binary |
| 2026-12-14 | Sign-in uses a GitHub App (ID 6205571, client ID `Iv23li4OHhjdBVS0NRqg`, owned by SpyridonLaz): device flow, Contents read-only, installed only on chosen repos | Narrow access instead of an OAuth App's full `repo` scope |
| 2026-12-13 | `catalog/**` is byte-exact in git (`.gitattributes -text`) | The signature covers exact bytes; `core.autocrlf` would break it |
| 2026-12-13 | ~~Launcher ships a per-user installer (no admin)~~ superseded 2026-12-15 | User request ("installable like other programs") |
| 2026-12-15 | Installable like normal software, with UAC: the launcher's `setup.exe` is per machine (Program Files) and its self-update downloads, verifies and runs the new setup; apps ship their own `<id>-<version>-win-x64-setup.exe` (Inno Setup) that the launcher verifies and runs elevated, removed through their own `unins000.exe`. Zip-only apps keep working per user. Supersedes the no-admin rule and the 2026-12-12 portable-zip-only row | User: "make this and all the apps installable, with uac to be used, like normal software" |
| 2026-12-16 | Product name **Forge Launcher**, wordmark FORGE (icon F + "ORGE"). Only user-visible text changed: exe, crate, keyring/user-agent ids, `%LOCALAPPDATA%\AppSuite\` and the Program Files folder keep `app-suite-launcher` / App Suite Launcher, so existing installs keep working. GitHub repo renamed to `SpyridonLaz/forge-launcher` in v0.11.0 (2026-12-17) | User: "rename app suite launcher to Forge launcher" / `forge-launcher` repo |
| 2026-12-13 | Launcher icon: monogram **F** in a square frame, blue middle arm (concept 3 of 10) | User choice |
| 2026-12-13 | Live catalog served from an orphan `catalog` branch (list + signature in one CI commit); main keeps the source and the bundled copy | User asked for a dedicated branch; also ends the window where main had a new list but the old signature |
| 2026-12-13 | Look matches ArtCraft Launcher 0.20.8 exactly: its palette, Inter/Archivo/Geist Mono (OFL, bundled), its card hover (wash, top rule, icon rise; no card lift, no glow) | User: "colours, fonts, effects not the same, I want them the same"
| 2026-12-12 | Catalog gets optional `website` (`https://` only, opened in the browser, never fetched) | Needed for ⋯ → Website |

## Superseded
| Was | Replaced by |
|---|---|
| Tauri (Rust) | Rust + egui (2026-12-12) |
| Exes on a dedicated branch | Per-app GitHub Releases (2026-12-12) |
