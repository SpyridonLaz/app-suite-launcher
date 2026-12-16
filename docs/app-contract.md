# App contract — what an app must publish to appear in Forge Launcher

The single definition of "launcher-ready". The launcher's code enforces it (`crates/core`: `catalog.rs`, `checksums.rs`, `version.rs`; `crates/native`: `app_meta.rs`); the `/launcher-ready` skill prepares apps to meet it. Change this file together with that code.

It doesn't matter how the app was made (Claude, ChatGPT/Codex, by hand) or in what stack: the launcher only sees a GitHub Release.

## 1. Release (in the app's own GitHub repo)
| Rule | Detail |
|---|---|
| Tag | SemVer, optional `v`: `v1.4.0`, `v1.5.0-beta.1`. Tags that aren't SemVer are ignored. A pre-release is offered (with a PREVIEW badge) only while the app has no installable stable release. No leading zeros and no build metadata (`+build`): it doesn't count towards "newer" and GitHub may rename `+` in asset names. |
| File names in the package | Printable ASCII only, no top-level name starting with `@` (Windows' `tar` can't store other names reliably). The `exe` path must match the real file's casing. |
| Installer asset (preferred) | An asset ending in `-win-x64-setup.exe` (Inno Setup; e.g. `my-app-1.4.0-win-x64-setup.exe`), listed in `SHA256SUMS.txt`. When the release has one, the launcher runs it as administrator (UAC prompt) and ignores the zip. It must: use `DefaultDirName={autopf}\<id>` (the launcher passes `/DIR=` with the folder it chose, `%ProgramFiles%\<id>` unless the user picked one), install the app's exe (`exe` in `launcher-entry.json`, else the only `.exe`) directly in that folder, keep the default uninstaller `unins000.exe` there, install and uninstall silently with `/SILENT /NORESTART /SP- /SUPPRESSMSGBOXES`, and upgrade in place over an older version (same `AppId`). Several setup assets make the release uninstallable. |
| Package asset (zip) | Exactly one asset whose name ends in `-win-x64.zip` (e.g. `my-app-1.4.0-win-x64.zip`), unless `launcher-entry.json` sets `asset_pattern`. With none, or several and no pattern, the release can't be installed and the launcher says why. |
| Checksums asset | `SHA256SUMS.txt`, `sha256sum` format: `<64 lowercase hex><two spaces><asset name>` per line. Must list the package. Any malformed line rejects the file. |
| Release body | Markdown release notes; shown as "What's new". |
| Repo visibility | Private repos work for users whose GitHub account can read them; public repos for everyone. |

## 2. Package (the zip; only needed when there is no setup.exe)
| Rule | Why |
|---|---|
| Portable: runs from any folder after unzipping, without an installer, admin rights, or anything outside the zip except the OS (and WebView2 for web-view apps — present on Windows 11). | The launcher just extracts it to `%LOCALAPPDATA%\AppSuite\apps\<id>\<version>\`. |
| Contains the exe at the path given by `launcher-entry.json`'s `exe` (e.g. `MyApp.exe` or `bin/MyApp.exe`), or, with no `exe`, exactly one `.exe` at the zip root. | That's what OPEN starts. |
| Paths inside the zip are relative, `/`-separated, no `..`, no absolute paths, no links. | Unsafe entries make the launcher refuse the package. |
| **Never writes into its own folder** at runtime: settings, data, logs, caches go to `%APPDATA%\<App>` or `%LOCALAPPDATA%\<App>`. | Each update installs into a new version folder and deletes the old one. |
| No secrets inside (API keys, tokens, passwords). Ask the user at first run and keep them in Windows Credential Manager or the user's app-data folder. | Anyone who can download the release can read them. |
| Works when started with the working directory set to its own folder, and also when not (resolve files relative to the exe, not the CWD). | The launcher starts it from its install folder; a shortcut may not. |

## 3. `launcher-entry.json` (at the root of the app's repo)
Read at the tag of the newest release (stable first, else the newest pre-release; with no release, from the default branch), so it must be committed before tagging. A missing file uses all the defaults below. Missing or invalid fields use their own defaults and leave valid fields intact. `id`, `repo` and `publisher` in the file are ignored.
```json
{ "name": "My App", "color": "#4F8CFF", "tagline": "What it's for, in a few words",
  "description": "A paragraph or two for the details view.",
  "features": [ { "title": "Sketches", "text": "Lines, arcs and splines with constraints." } ],
  "platforms": ["Windows"],
  "exe": "MyApp.exe", "icon": "assets/icon.png", "website": "https://my-app.example" }
```
| Field | Rule | When missing |
|---|---|---|
| `color` | `#RRGGBB` | `#4F8CFF` |
| `name` | ≤ 60 chars | the repo name |
| `tagline` | ≤ 120 chars, one line | the repo's GitHub description |
| `description` | ≤ 2000 chars, line breaks allowed | none |
| `features` | ≤ 12 of `{ "title": ≤ 60, "text": ≤ 400 }` | none |
| `platforms` | ≤ 8 short names, shown only | "Windows" |
| `exe` | relative path inside the zip, ends in `.exe` | the one `.exe` at the zip root |
| `icon` | `.png` path inside the app's repo, ≤ 1 MB, ≤ 1024×1024 (256×256 is ideal) | a letter tile in the app's colour |
| `website` | `https://`, ≤ 200 chars, no `user@` | the repo's homepage |
| `asset_pattern` | `{id}`/`{version}` placeholders, must contain `{version}`, end in `.zip` | the one `*-win-x64.zip` |

The launcher keeps each tag's copy (and icon) in its cache, so changing the file takes effect with the next release.

## 4. Catalog entry (in the launcher repo: `catalog/apps.json`, schema 3)
```json
{ "repo": "owner/my-app" }
```
| Field | Rule |
|---|---|
| `repo` | `owner/name` of the app's GitHub repo, as it is named now (a renamed repo shows "renamed or moved" until this is updated). |

The install id (and folder, `apps\<id>\`) is the repo name in lowercase with other characters turned into `-`: renaming the repo changes it. The publisher is the repo owner. An invalid entry is skipped (others still load). After editing, the catalog is re-signed by the launcher repo's GitHub Action and published as `catalog/apps.v3.json` on the `catalog` branch — never commit a hand-made `.sig`.
