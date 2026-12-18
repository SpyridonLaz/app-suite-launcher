# Forge Launcher

A native Windows desktop launcher built with Rust and `egui` that installs, updates, launches, and removes your apps directly from their GitHub Releases.

## Features

- **Unified app library** — Dark list and grid views with search, pinning, hiding, an app details view, and Markdown release notes (*What's new*).
- **One-click installs, updates, and rollbacks** — Install or update individual apps, run **Update all** through a one-at-a-time install queue, switch to older releases, configure launch arguments, or uninstall cleanly.
- **Installers and portable packages** — Supports per-machine Inno Setup installers (`*-win-x64-setup.exe`, run elevated via UAC) as well as portable per-user `.zip` packages extracted side-by-side with Start Menu shortcuts.
- **Signed catalog & verified downloads** — The catalog is Ed25519-signed in CI and verified against a pinned public key before parsing. Every downloaded installer or archive is verified against the release's `SHA256SUMS.txt` before execution or extraction.
- **Optional GitHub sign-in** — Sign in via GitHub device flow to access private app repositories and higher API rate limits. Tokens are stored exclusively in Windows Credential Manager and are stripped across redirects.
- **System tray & single instance** — Closing the window minimizes Forge Launcher to the Windows system tray so active installs continue in the background; launching a second instance focuses the existing window.
- **Self-updating** — Detects newer Forge Launcher releases on GitHub and updates itself in place.

## Installation

Download the latest release from [GitHub Releases](https://github.com/SpyridonLaz/forge-launcher/releases) (Windows 10/11 x64):

- **Installer (recommended):** `app-suite-launcher-<version>-win-x64-setup.exe` — installs per machine to `%ProgramFiles%\App Suite Launcher\`, creates Start Menu shortcuts, and registers an entry in Windows Installed Apps.
- **Portable:** `app-suite-launcher-<version>-win-x64.zip` — extract anywhere and run `app-suite-launcher.exe`.

> **Note:** The binary (`app-suite-launcher.exe`), install folder (`%ProgramFiles%\App Suite Launcher\`), and data directory (`%LOCALAPPDATA%\AppSuite\`) intentionally keep their original pre-rename names so existing installations upgrade seamlessly.

## Publishing an App to Forge Launcher

Forge Launcher works with any Windows app regardless of language or framework — it only consumes GitHub Releases.

1. **Meet the app contract** — Publish a SemVer GitHub Release (`vX.Y.Z`) containing either a `*-win-x64-setup.exe` installer or a portable `*-win-x64.zip`, along with `SHA256SUMS.txt`, and an optional `launcher-entry.json` at the repo root (display name, tagline, accent colour, description, features, icon, executable path, website). See [`docs/app-contract.md`](docs/app-contract.md) for the full specification.
2. **Add the repository to the catalog** — Append `{ "repo": "owner/name" }` to [`catalog/apps.json`](catalog/apps.json) on `main`. The [`Sign catalog`](.github/workflows/sign-catalog.yml) GitHub Action signs the list with Ed25519 and publishes `catalog/apps.v3.json` and its signature together on the `catalog` branch.

## Building from Source

### Prerequisites

- Windows 10 or 11 (x64)
- Rust stable toolchain (`rustup`, MSVC target)
- Visual Studio 2022 Build Tools (*Desktop development with C++* workload)
- *(Optional)* [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`iscc`) to build the Windows installer

### Commands

```powershell
# Run in debug mode
cargo run -p app-suite-launcher

# Run the test suite
cargo test --workspace

# Run release-only self-update tests
cargo test --release -p suite-native --test self_update

# Lint and format
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all

# Build a release executable (target\release\app-suite-launcher.exe)
cargo build --release -p app-suite-launcher
```

To enable GitHub device-flow sign-in in a local build, set `APP_SUITE_GITHUB_CLIENT_ID` in the environment before compiling (device flow uses no client secret). Builds compiled without it work signed out for public repositories.

## Workspace Layout

| Path | Purpose |
|---|---|
| `apps/launcher` | Desktop binary (`app-suite-launcher`): `eframe`/`egui` host, system tray, single-instance lock, embedded icon |
| `apps/catalog-sign` | CLI tool for Ed25519 key generation (`keygen`) and catalog signing/verification (`sign`) |
| `crates/core` | Pure logic (`suite-core`): catalog schema & Ed25519 verification, `SHA256SUMS.txt` parsing, SemVer comparison |
| `crates/native` | Platform & I/O (`suite-native`): GitHub API with ETag cache, device-flow auth, Credential Manager, downloads, bounded zip extraction, elevated setup execution, Start Menu shortcuts, state, self-update |
| `crates/ui` | Interface (`suite-ui`): list/grid views, details modal, install queue, settings, theme, and bundled fonts |
| `catalog/` | Source catalog (`apps.json`, schema 3) |
| `installer/` | Per-machine Inno Setup script (`launcher.iss`) |
| `docs/app-contract.md` | Specification for launcher-ready apps |

## Security

- **`unsafe_code = "forbid"`** across the entire Rust workspace.
- **Signed catalog:** Verified with Ed25519 against the pinned public key (`crates/core/assets/catalog.pub`) before JSON parsing.
- **Verified packages:** Every `.zip` and `-setup.exe` must match `SHA256SUMS.txt`. Zip extraction rejects path traversal (`..`), absolute paths, and links; setup installers remain locked open after hashing until execution finishes.
- **No silent token leaks:** GitHub tokens live only in Windows Credential Manager, are never logged or placed in URLs, and are dropped when following release-asset redirects.

## License & Acknowledgments

Dual-licensed under **MIT** or **Apache-2.0** (see [`Cargo.toml`](Cargo.toml)).

The colour palette, typography scale, font setup, and app-card layout and hover effects are adapted from [ArtCraft Launcher](https://github.com/storytold/craft-launcher) under the MIT License. Bundled fonts (Inter, Archivo, Geist Mono) are licensed under the SIL Open Font License 1.1. See [`NOTICE`](NOTICE) for full third-party notices.
