# App contract — what an app must publish to appear in App Suite Launcher

The single definition of "launcher-ready". The launcher's code enforces it (`crates/core`: `catalog.rs`, `checksums.rs`, `version.rs`); the `/launcher-ready` skill prepares apps to meet it. Change this file together with that code.

It doesn't matter how the app was made (Claude, ChatGPT/Codex, by hand) or in what stack: the launcher only sees a GitHub Release.

## 1. Release (in the app's own GitHub repo)
| Rule | Detail |
|---|---|
| Tag | SemVer, optional `v`: `v1.4.0`, `v1.5.0-beta.1`. Tags that aren't SemVer are ignored. Pre-releases are only offered to users who opt in. No leading zeros and no build metadata (`+build`): it doesn't count towards "newer" and GitHub may rename `+` in asset names. |
| File names in the package | Printable ASCII only, no top-level name starting with `@` (Windows' `tar` can't store other names reliably). The `exe` path must match the real file's casing. |
| Package asset | `<id>-<version>-win-x64.zip` (version without `v`), unless the catalog entry sets another `asset_pattern`. |
| Checksums asset | `SHA256SUMS.txt`, `sha256sum` format: `<64 lowercase hex><two spaces><asset name>` per line. Must list the package. Any malformed line rejects the file. |
| Release body | Markdown release notes; shown as "What's new". |
| Repo visibility | Private repos work for users whose GitHub account can read them; public repos for everyone. |

## 2. Package (the zip)
| Rule | Why |
|---|---|
| Portable: runs from any folder after unzipping, without an installer, admin rights, or anything outside the zip except the OS (and WebView2 for web-view apps — present on Windows 11). | The launcher just extracts it to `%LOCALAPPDATA%\AppSuite\apps\<id>\<version>\`. |
| Contains the exe at the path given by the catalog's `exe` (e.g. `MyApp.exe` or `bin/MyApp.exe`). | That's what OPEN starts. |
| Paths inside the zip are relative, `/`-separated, no `..`, no absolute paths, no links. | Unsafe entries make the launcher refuse the package. |
| **Never writes into its own folder** at runtime: settings, data, logs, caches go to `%APPDATA%\<App>` or `%LOCALAPPDATA%\<App>`. | Each update installs into a new version folder and deletes the old one. |
| No secrets inside (API keys, tokens, passwords). Ask the user at first run and keep them in Windows Credential Manager or the user's app-data folder. | Anyone who can download the release can read them. |
| Works when started with the working directory set to its own folder, and also when not (resolve files relative to the exe, not the CWD). | The launcher starts it from its install folder; a shortcut may not. |

## 3. Catalog entry (in the launcher repo: `catalog/apps.json`, schema 1)
```json
{ "id": "my-app", "name": "My App", "tagline": "What it's for, in a few words",
  "repo": "owner/my-app", "publisher": "Me", "color": "#4F8CFF",
  "exe": "MyApp.exe" }
```
| Field | Rule |
|---|---|
| `id` | 1–40 chars: lowercase letters, digits, single inner hyphens. Never changes after first release (it's the install folder). |
| `name` | 1–60 chars, shown on the card. |
| `tagline` | optional, ≤ 120 chars. |
| `repo` | `owner/name` of the app's GitHub repo. |
| `publisher` | 1–60 chars. |
| `color` | `#RRGGBB`, the app's accent. |
| `exe` | relative path inside the zip, ends in `.exe`. |
| `asset_pattern` | optional, default `{id}-{version}-win-x64.zip`; must contain `{version}`, end in `.zip`. |
| `icon` | optional, `.png` path inside the launcher repo (e.g. `catalog/icons/my-app.png`, 256×256). |
| `website` | optional, `https://` address ≤ 200 chars, no user info (`user@`); shown as ⋯ → Website. |

Unknown fields are ignored. An invalid entry is skipped (others still load). After editing, the catalog is re-signed by the launcher repo's GitHub Action — never commit a hand-made `.sig`.
