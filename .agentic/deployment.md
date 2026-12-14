# Deployment

## Launcher → GitHub Releases of the launcher repo (not set up)
Plan:
1. Tag `vX.Y.Z` → Actions builds `app-suite-launcher-X.Y.Z-win-x64-setup.exe` (per-user installer, `installer/launcher.iss`) + the portable `app-suite-launcher-X.Y.Z-win-x64.zip` + `SHA256SUMS.txt` (both) → Release.
   - Installer: no admin; exe in `%LOCALAPPDATA%\Programs\App Suite Launcher\`, Start-menu shortcut, optional desktop shortcut, entry in Installed apps. Data stays in `%LOCALAPPDATA%\AppSuite\`; uninstall asks before deleting it (silent uninstall keeps it). Never change the `AppId` GUID in the `.iss`.
   - Icon: `assets/icon/launcher.ico`, drawn by `python assets/icon/make_icon.py` (no dependencies); embedded in the exe by `apps/launcher/build.rs`, window icon from `icon-64.rgba`.
2. Catalog change (edit `catalog/apps.json` on main, push; schema 2 = `{repo, color}` rows only) → Actions signs it and force-pushes **one commit** to the orphan `catalog` branch holding `catalog/apps.v2.json` + `.sig` (read by launchers ≥ 0.5.0; 0.4.x keep their cached list until they self-update) (`CATALOG_BRANCH`). Everything else about an app comes from its own repo (`launcher-entry.json`, About, releases; `docs/app-contract.md` §3). **No launcher release is needed** to add or change an app; launchers pick it up on their next refresh. The copy on main is also bundled into the exe as the offline fallback.
   - Transition: the workflow still commits `apps.json.sig` to main for 0.3.0 launchers, which read main. Remove that step once they've updated.
   - Before releasing 0.4.0, the workflow must have run once (push or run it by hand) so the `catalog` branch exists; otherwise new launchers fall back to their cached or bundled list with a warning.
   - **Tag a launcher release only after CI's "Sign catalog" commit has landed** on main: the release job runs the tests, and `the_committed_catalog_verifies_against_the_pinned_key` fails on a catalog edit whose signature isn't committed yet.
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
