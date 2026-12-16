# Deployment

## Launcher → GitHub Releases of the launcher repo (not set up)
Plan:
1. Tag `vX.Y.Z` → Actions builds `app-suite-launcher-X.Y.Z-win-x64-setup.exe` (per-user installer, `installer/launcher.iss`) + the portable `app-suite-launcher-X.Y.Z-win-x64.zip` + `SHA256SUMS.txt` (both) → Release.
   - Installer: per machine (UAC); exe in `%ProgramFiles%\App Suite Launcher\` (folder keeps the old name; product name is Forge Launcher), all-users Start-menu shortcut, optional desktop shortcut, entry in Installed apps. Data stays in `%LOCALAPPDATA%\AppSuite\`; uninstall asks before deleting it (silent uninstall keeps it). Never change the `AppId` GUID in the `.iss`.
   - Icon: `assets/icon/launcher.ico`, drawn by `python assets/icon/make_icon.py` (no dependencies); embedded in the exe by `apps/launcher/build.rs`, window icon from `icon-64.rgba`.
2. Edit `catalog/apps.json` on main with one `{repo}` row per app (schema 3). Actions signs and publishes `catalog/apps.v3.json` and its signature together on the `catalog` branch. Older launchers retain the last signed v2 snapshot. Each app owns its accent and other metadata in `launcher-entry.json` (see `docs/app-contract.md`). The launcher bundles the repo list for offline use.
   - Before releasing 0.4.0, the workflow must have run once (push or run it by hand) so the `catalog` branch exists; otherwise new launchers fall back to their cached or bundled list with a warning.
   - The signature lives only on the `catalog` branch; main holds the unsigned list (launchers ≤ 0.3.0, which read main, are no longer supported).
3. The installed launcher finds the new Release and offers "Update and restart".

## Each app → its own GitHub Releases (convention to adopt in every app repo)
- Asset: exactly one `*-win-x64.zip` (portable; the exe named in `launcher-entry.json`, or the only root `.exe`, inside it).
- `launcher-entry.json` at the repo root, committed before the tag (name, tagline, description, features, icon…).
- Asset: `SHA256SUMS.txt` (`sha256sum` format, one line per asset).
- Release body = release notes (shown as "What's new").
- Tag = SemVer `vX.Y.Z`.

Works locally but **not** for other people:
- Unsigned exes trigger SmartScreen "Windows protected your PC" and may hit Defender — see `decisions.md` Open (code signing).
- Private repos: a user without access to a repo sees it fail; show "No access" instead of an error.

Destructive or production-facing commands are confirmed with the user every time.
