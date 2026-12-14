# To do

## Waiting on the user
- [ ] Publish the first BitBurrow preview, merge the catalog update and verify installation with prereleases enabled.
- [ ] Answer the open questions in `decisions.md` → Open
- [x] First catalog: GitForge (2026-12-13)
- [ ] List the other AI-built apps for the catalog
- [x] Create the launcher's GitHub repo and push (2026-12-13, now public)
- [ ] Add the catalog private key as repo secret `CATALOG_SIGNING_KEY` (file: `%USERPROFILE%\.app-suite\catalog-signing.key`), then delete the file
- [ ] Set repo variable `APP_SUITE_GITHUB_CLIENT_ID` once the device-flow app is registered
- [ ] Register the GitHub App / OAuth App for device flow (enable device flow) — gives the client ID

- [ ] Run `/launcher-ready <app folder>` on the first app to publish a real release

## Next
- [x] `git init` and add a Rust `.gitignore` (2026-12-12; nothing committed yet)
- [x] Scaffold the Cargo workspace: `crates/core`, `crates/ui`, `apps/launcher` (2026-12-12)
- [x] Core: catalog types + Ed25519 verify + semver compare (tests by tester, 2026-12-12)
- [x] Catalog signing keypair + `apps/catalog-sign` + `sign-catalog.yml` (2026-12-13)
- [x] `crates/native`: device-flow sign-in + keyring, Releases with ETag cache, download → verify → extract → state.json (2026-12-13)
- [x] UI wired to the backend, mock removed (2026-12-13)
- [x] Launcher self-update in place (rename running exe, restart) — v0.3.0
- [ ] Start-menu shortcuts on install
- [ ] Pre-release opt-in setting
- [ ] App-repo release workflow template (zip + SHA256SUMS.txt) to copy into each app
