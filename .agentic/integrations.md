# Integrations

| Service | Use | Status |
|---|---|---|
| GitHub device flow (GitHub App, ID 6205571) | User sign-in; token to read private repos the app is installed on | set up 2026-12-14; client ID in repo variable `APP_SUITE_GITHUB_CLIENT_ID`, first in v0.6.0 |
| GitHub REST API | Catalog file (Contents API), Releases list, asset download | planned |
| GitHub Actions | Build/sign/release the launcher; sign `catalog/apps.json`; each app repo builds its zip + `SHA256SUMS.txt` | planned |
| Windows Credential Manager | Stores the GitHub token | planned |

Keys and secrets never go in the repo; list where each one is stored, not its value.

| Secret | Where |
|---|---|
| GitHub user token | Windows Credential Manager, per user |
| Device-flow client ID | Public; compiled into the launcher (not a secret) |
| Catalog Ed25519 private key | GitHub Actions secret on the launcher repo only |
| Code-signing certificate | ⚠ TBD (see `decisions.md` Open) |
