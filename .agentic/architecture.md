# Architecture

## Target
```text
launcher repo (private now)                       each app repo (private now)
  catalog/apps.json → catalog branch◀──┐            Releases: <app>-<ver>-win-x64.zip
  Releases: launcher self-update zip   │                      SHA256SUMS.txt
                                        │  GitHub API, Bearer token (device flow)
                     ┌──────────────────┴──────────────────┐
                     │  App Suite Launcher (Rust + egui)    │
                     │  catalog → releases → queue → install │
                     └──────────────────┬──────────────────┘
                                        ▼
  %LOCALAPPDATA%\AppSuite\  apps\<id>\<version>\…  state.json  cache\  logs\
  Token: Windows Credential Manager
```

- **Catalog = which apps exist.** Fetched from the launcher repo via the Contents API, verified with the pinned Ed25519 public key *before* parsing; last verified copy cached; a bundled copy is the offline fallback. Schema 1 and the per-app release rules: `../docs/app-contract.md`.
- **Releases = which versions exist.** `GET /repos/{repo}/releases` (authenticated: 5000 req/h). Cache with ETags; check on start and every N minutes.
- **Download.** Private assets: `GET /repos/{repo}/releases/assets/{id}` with `Accept: application/octet-stream` → follow redirect **without** the token. Stream to `cache\`, verify SHA-256 against the release's `SHA256SUMS.txt`, then extract.
- **Install = portable, per user, side-by-side versions.** Extract into `apps\<id>\<version>\`, then point `state.json` (and the Start-menu `.lnk`) at it; old version deleted after success. Gives atomic updates and one-step rollback. Bounded zip extraction (no `..`, absolute paths or links; size/file caps).
- **Queue.** One install job at a time; others show "Waiting for another app…". Cancel per job. An app that is running is not replaced (check its process from the install folder).
- **Self-update.** Same pipeline against the launcher's own Releases; Windows can't overwrite a running exe → rename current exe, write new one, restart, clean up on next start.
- **Auth.** GitHub device flow → token in Credential Manager (`keyring`). Sign-out deletes it. No token → only public repos work.

## Stack
| Layer | Choice | Why |
|---|---|---|
| Language | Rust (edition 2024) | User choice; same as ArtCraft Launcher |
| UI | egui / eframe (0.37 line, as in craft-launcher) | Native, small, no web view; matches the reference look |
| HTTP | `ureq` or `reqwest` (blocking, rustls) [assumed] | Simple threads + channels to the UI |
| Crypto | `ed25519-dalek` (catalog), `sha2` (packages) | Same as reference |
| Zip | `zip` | Portable packages |
| Secrets | `keyring` (Windows Credential Manager) | No token on disk |
| Data | `serde` / `serde_json`, `semver` | Catalog, state, versions |
| Workspace | `crates/core` (catalog, versions, no I/O), `crates/native` (http, install, queue, auth), `crates/ui` (egui), `apps/launcher` (binary) [assumed, mirrors reference] | Testable core without network or UI |

Rust/egui workspace lessons: `../../.agentic/knowledge/index.md` (none for Rust yet — capture with `/knowledge-capture`).

## Today (2026-12-12)
| Piece | State |
|---|---|
| `crates/core` | Catalog parse + Ed25519 verify + row validation, `SHA256SUMS.txt` parse/verify, SemVer tags + update state |
| `crates/ui` | Dark list + grid views, update banner, toolbar (refresh, update all, search, view toggle), ⋯ menu, release-notes dialog; on mock data with a simulated one-at-a-time queue |
| `apps/launcher` | eframe binary, 1280×800 window |
| `crates/native` | not started (HTTP, device flow, keyring, download, extract, process detection, self-update) |
| App contract | `docs/app-contract.md`; apps prepared by the workspace skill `/launcher-ready` |
| Reference | craft-launcher shallow clone was read in a session scratchpad (temporary); re-clone to `..\_refs\` if needed |
