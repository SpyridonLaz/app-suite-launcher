# To do

- [ ] Build the 0.10.0 setup with ISCC (not installed locally) and try by hand: UAC prompt, migration from a per-user install, self-update with /RELAUNCH=1, an app setup.exe install/uninstall.
- [ ] Make GitForge and BitBurrow publish a `-win-x64-setup.exe` (`/launcher-ready`).
- [x] Place the publisher badge under the app name on grid cards.
- [x] Move app colours into optional manifest fields and preserve the signed v2 catalog for older clients.

## Waiting on the user
- [ ] Publish the first BitBurrow preview, merge the catalog update and verify installation with prereleases enabled.
- [ ] Answer the open questions in `decisions.md` → Open
- [x] First catalog: GitForge (2026-12-13)
- [ ] List the other AI-built apps for the catalog
- [x] Create the launcher's GitHub repo and push (2026-12-13, now public)
- [ ] Add the catalog private key as repo secret `CATALOG_SIGNING_KEY` (file: `%USERPROFILE%\.app-suite\catalog-signing.key`), then delete the file
- [x] Register the GitHub App for device flow — client ID `Iv23li4OHhjdBVS0NRqg` (2026-12-14)
- [x] Set repo variable `APP_SUITE_GITHUB_CLIENT_ID` (2026-12-14); first build with sign-in is v0.6.0

- [ ] Run `/launcher-ready <app folder>` on the first app to publish a real release

## Next
- [x] `git init` and add a Rust `.gitignore` (2026-12-12; nothing committed yet)
- [x] Scaffold the Cargo workspace: `crates/core`, `crates/ui`, `apps/launcher` (2026-12-12)
- [x] Core: catalog types + Ed25519 verify + semver compare (tests by tester, 2026-12-12)
- [x] Catalog signing keypair + `apps/catalog-sign` + `sign-catalog.yml` (2026-12-13)
- [x] `crates/native`: device-flow sign-in + keyring, Releases with ETag cache, download → verify → extract → state.json (2026-12-13)
- [x] UI wired to the backend, mock removed (2026-12-13)
- [x] Launcher self-update in place (rename running exe, restart) — v0.3.0
- [x] Start-menu shortcuts on install (0.11.0, `shortcuts.rs`)
- [ ] Pre-release opt-in setting
- [ ] App-repo release workflow template (zip + SHA256SUMS.txt) to copy into each app
