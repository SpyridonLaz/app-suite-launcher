# Changelog

Newest first. One line per change.

## 2026-12-14
- Catalog schema 2: rows are only `{repo, color}`; name, tagline, description, features, exe, icon and website come from the app repo's `launcher-entry.json` at the newest release tag (cached per tag under `cache\meta`), the repo's About and its owner (`crates/native/src/app_meta.rs`). Package = the one `*-win-x64.zip` (or `asset_pattern`), exe = manifest `exe` or the one root `.exe`. "Last updated" is the newest release's date; when nothing is installable the card says why; preview-only apps install with a PREVIEW badge. Clicking a card or row opens an App details modal (ArtCraft-style: icon, versions, actions, links, description, numbered features, latest release tiles and notes; ‹ › / arrow keys step through apps). Published as `catalog/apps.v2.json` on the `catalog` branch; the schema-1 list is no longer published. The first app's repo is `SpyridonLaz/gitforge`.
- Added the BitBurrow catalog entry and its embedded 256 × 256 PNG. The first release is a preview.
- v0.4.0: look matches ArtCraft Launcher 0.20.8 (palette, bundled Inter/Archivo/Geist Mono, card hover: wash, top rule, icon rise; no lift or glow); custom title bar with settings gear; Settings → Check for updates; live catalog read from the `catalog` branch (CI publishes list + signature in one commit; main still gets the signature for 0.3.0). NOTICE credits ArtCraft (MIT) and the fonts. Tests: 360 workspace. Skeptic: PASS WITH NOTES.

## 2026-12-13
- v0.3.0: per-user Inno Setup installer (`installer/launcher.iss`, built in `release.yml`), F monogram icon (`assets/icon/make_icon.py`, embedded via `build.rs`, window icon), launcher self-update in place (`crates/native/src/self_update.rs`: verified zip → rename running exe to `.old` → swap; banner Update / Restart now). Tests: 14 icon, 39 self-update (release), 315 workspace. Two skeptic passes; open: V-3 trust model (decisions.md).
- Mock data removed. New `crates/native`: signed catalog (network → cache → bundled), GitHub Releases with ETag cache, download → SHA-256 verify → path-checked zip extract → atomic swap → `state.json`, open / show in Explorer / uninstall, optional device-flow sign-in (token in Credential Manager). UI install queue drives the backend. Catalog signing key generated (`crates/core/assets/catalog.pub`), `apps/catalog-sign`, workflows `sign-catalog.yml` + `release.yml`. Repo made public.
- Fixed skeptic findings: packaging script (ASCII names, strict SemVer, exe casing, zip-vs-source check), workflow tag via `env:`, version compare ignores `+build`, `tagline: null` accepted, Open/Uninstall blocked during a job. 143 Rust tests + 30 packaging smoke cases.

## 2026-12-12
- ⋯ menu rebuilt like ArtCraft's (choose version, release notes, download again, open, launch options, show in Explorer, uninstall with confirm, website/repo/releases links, pin, hide); pinned/hidden/launch args persisted; catalog field `website`; vector icons; grid layout fix; device-name and checksum-name hardening.
- Scaffold: Cargo workspace (`crates/core`, `crates/ui`, `apps/launcher`), egui list/grid views on mock data, `docs/app-contract.md`; workspace skill `/launcher-ready` to onboard apps. Rust + VS Build Tools installed.
- Project kicked off with `/project-kickoff`: `CLAUDE.md` + `.agentic/` (AGENT, readme, architecture, integrations, deployment, design-system, user-flows, decisions, todo, roadmap, glossary, memory, risks, changelog). Reference studied: `storytold/craft-launcher` v0.20.7.
