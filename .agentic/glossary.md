# Glossary

| Term | Meaning |
|---|---|
| App | One of the user's AI-built Windows programs listed by the launcher |
| Catalog | `catalog/apps.json` in the launcher repo: which apps exist and how to show them; trusted only with a valid `.sig` |
| Release | A GitHub Release of an app repo: a version tag, its notes and its files |
| Package | The portable `.zip` of one app version (`<id>-<version>-win-x64.zip`) |
| Checksums | `SHA256SUMS.txt` in a Release; every package is checked against it |
| Install folder | `%LOCALAPPDATA%\AppSuite\apps\<id>\<version>\` |
| Queue | One install/update runs at a time; the rest show "Waiting for another app…" |
| Self-update | The launcher updating itself from its own Releases |
| Device flow | GitHub sign-in where the user types a short code at github.com/login/device |
