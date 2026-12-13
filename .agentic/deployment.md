# Deployment

## Launcher → GitHub Releases of the launcher repo (not set up)
Plan:
1. Tag `vX.Y.Z` → Actions builds `app-suite-launcher-X.Y.Z-win-x64-setup.exe` (per-user installer, `installer/launcher.iss`) + the portable `app-suite-launcher-X.Y.Z-win-x64.zip` + `SHA256SUMS.txt` (both) → Release.
   - Installer: no admin; exe in `%LOCALAPPDATA%\Programs\App Suite Launcher\`, Start-menu shortcut, optional desktop shortcut, entry in Installed apps. Data stays in `%LOCALAPPDATA%\AppSuite\`; uninstall asks before deleting it (silent uninstall keeps it). Never change the `AppId` GUID in the `.iss`.
   - Icon: `assets/icon/launcher.ico`, drawn by `python assets/icon/make_icon.py` (no dependencies); embedded in the exe by `apps/launcher/build.rs`, window icon from `icon-64.rgba`.
2. Catalog change → Actions signs `catalog/apps.json` → commits `apps.json.sig`.
3. The installed launcher finds the new Release and offers "Update and restart".

## Each app → its own GitHub Releases (convention to adopt in every app repo)
- Asset: `<id>-<version>-win-x64.zip` (portable; the exe named in the catalog inside it).
- Asset: `SHA256SUMS.txt` (`sha256sum` format, one line per asset).
- Release body = release notes (shown as "What's new").
- Tag = SemVer `vX.Y.Z`.

Works locally but **not** for other people:
- Unsigned exes trigger SmartScreen "Windows protected your PC" and may hit Defender — see `decisions.md` Open (code signing).
- Private repos: a user without access to a repo sees it fail; show "No access" instead of an error.

Destructive or production-facing commands are confirmed with the user every time.
