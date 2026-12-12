# To do

## Waiting on the user
- [ ] Answer the open questions in `decisions.md` → Open
- [ ] List the AI-built apps (name, repo, exe) for the first catalog
- [ ] Create the launcher's GitHub repo (private) and push this folder
- [ ] Register the GitHub App / OAuth App for device flow (enable device flow) — gives the client ID

- [ ] Run `/launcher-ready <app folder>` on the first app to publish a real release

## Next
- [x] `git init` and add a Rust `.gitignore` (2026-12-12; nothing committed yet)
- [x] Scaffold the Cargo workspace: `crates/core`, `crates/ui`, `apps/launcher` (2026-12-12)
- [x] Core: catalog types + Ed25519 verify + semver compare (tests by tester, 2026-12-12)
- [ ] Generate the catalog signing keypair; public key into `crates/core/assets/`, private key → Actions secret
- [ ] Catalog signing workflow in the launcher repo (signs `catalog/apps.json` on change)
- [ ] Create `crates/native`
- [ ] Native: device-flow sign-in + keyring; Releases fetch with ETag cache
- [ ] Native: download → SHA-256 verify → bounded zip extract → state.json; install queue
- [ ] UI: dark list view from the design system with a mock state, then wire it up
- [ ] App-repo release workflow template (zip + SHA256SUMS.txt) to copy into each app
