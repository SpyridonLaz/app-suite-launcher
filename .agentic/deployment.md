# Deployment

## Launcher → GitHub Releases of the launcher repo (not set up)
Plan:
1. Tag `vX.Y.Z` → Actions builds `app-suite-launcher-X.Y.Z-win-x64.zip` + `SHA256SUMS.txt` → Release.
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
