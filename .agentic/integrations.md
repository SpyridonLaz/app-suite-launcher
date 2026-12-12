# Integrations

| Service | Use | Status |
|---|---|---|
| GitHub device flow (GitHub App or OAuth App) | User sign-in; token to read private repos | not set up — app type is Open in `decisions.md` |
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
