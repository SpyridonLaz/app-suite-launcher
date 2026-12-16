# AGENT.md — Forge Launcher agent entry point

Forge Launcher is a native Windows desktop launcher for the user's own AI-built apps. It is for the user first (private GitHub repos) and for public users later. Goal: one window to install, update, open and remove every app, the way ArtCraft Launcher does for the Craft App Suite.

## Reading order
1. `readme.md` — what it is, its scope
2. `architecture.md` — catalog, downloads, install layout, self-update, crates
3. `glossary.md` — terms (catalog, release, portable package…)
4. `design-system.md` — visual rules (mandatory for UI work)
5. `memory.md`, `decisions.md` — standing rules and past choices (never re-propose rejected ideas)
6. `roadmap.md`, `todo.md` — what's open
7. `risks.md` — open risks (written by the `skeptic` subagent; read before touching the code it names)
8. `user-flows.md`, `integrations.md`, `deployment.md`, `changelog.md` — as needed

## Hard rules
- **One fact, one place.** Link, don't copy.
- **Reference, don't copy.** `storytold/craft-launcher` (MIT/Apache-2.0) is a design reference. Re-implement its ideas; if code is ever copied, keep its licence notice in `NOTICE`. **Never** use the ArtCraft name, logo, "A" mark or app icons (separate brand licence).
- **Nothing runs unverified.** Every downloaded package is checked against the release's `SHA256SUMS.txt` before it is extracted. The catalog is accepted only with a valid Ed25519 signature from the pinned public key.
- **Secrets never touch disk or logs.** The GitHub token lives only in Windows Credential Manager. The catalog signing private key lives only in a GitHub Actions secret. Never log a token or put one in a URL.
- **Token never follows a redirect.** Private release-asset downloads redirect to a signed storage URL: drop the `Authorization` header on any redirect.
- **Elevation only for a verified installer; no script hosts.** The launcher itself never runs as admin. Apps with a `*-win-x64-setup.exe` and the launcher's own updates are installed by running that setup through UAC (`crates/native/src/elevate.rs`, `setup.rs`), only after its SHA-256 matches `SHA256SUMS.txt`, with the file locked open until the setup ends. Never start PowerShell/cmd to install (Defender lesson from craft-launcher ADR 0003). Zip-only apps still install per user under `%LOCALAPPDATA%`.
- **Never replace a running app.** Updates wait until the app has exited.
- Mark invented/sample values as placeholders and ask the user for real ones.
- After each change, keep `todo.md`, `changelog.md` and `decisions.md` current.
- **Every change bumps the minor version.** Any change except catalog-only changes (`catalog/`) raises the minor version in the root `Cargo.toml` (0.7.0 → 0.8.0) and updates `Cargo.lock` (`cargo update -w`). Catalog-only changes don't bump the version.

## How to run
Toolchain: Rust stable (rustup, MSVC) + VS 2022 Build Tools (C++ workload). If `cargo` isn't found in an old shell, open a new one or use `%USERPROFILE%\.cargo\bin\cargo.exe`.
- Run (mock data): `cargo run -p app-suite-launcher`
- Test: `cargo test --workspace`
- Lint: `cargo clippy --workspace --all-targets -- -D warnings` · format: `cargo fmt --all`
- Release build: `cargo build --release -p app-suite-launcher` → `target/release/app-suite-launcher.exe` (release workflow ⚠ TBD)

Layout: `crates/core` (catalog, checksums, versions — pure logic), `crates/ui` (egui; `queue.rs` = install queue, data from the backend), `apps/launcher` (binary). `crates/native` (network, install, auth, state; `backend.rs` is the UI's only entry point), `apps/catalog-sign` (key generation + CI signing). What apps must publish: `docs/app-contract.md`.

## Analysis rules
- Source of truth for data: the signed `catalog/apps.json` in the launcher repo (which apps exist) and each app's GitHub Releases (versions, files). Local state: `%LOCALAPPDATA%\AppSuite\state.json` [assumed path].
- Ignore when analyzing: `target/`, the scratch reference clone of craft-launcher.
- Changelog prefix: none (single folder).
