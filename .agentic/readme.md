# App Suite Launcher

A native Windows launcher (Rust + egui) that installs, updates, opens and removes the user's own AI-built apps, downloaded from their GitHub Releases.

## Goal
Replace hunting through release pages with one window: every app listed, its installed and latest version shown, one click to install/update/open, plus "Update all" and a launcher that updates itself.
**Success looks like:** ⚠ TBD (3-month target not asked yet; suggested: the user's own apps install and update from private repos on their PCs, end to end).

## Who it's for
The user, on their own Windows PCs, now. Public users later — so auth, signing and catalog trust are designed for strangers from day one.

## Scope
| Item | What it does / contains | Priority |
|---|---|---|
| Signed catalog | `catalog/apps.json` + `.sig` in the launcher repo lists the apps (id, name, tagline, icon, colour, repo) | must |
| GitHub sign-in | Device-flow sign-in; token in Windows Credential Manager; reads private repos | must |
| App library | Dark list and grid views, search, status badge (Not installed · Installed · Update available · Installing · Waiting), installed → latest version, date, publisher | must |
| Install | Download portable `.zip` from the app's latest Release, verify `SHA256SUMS.txt`, extract to `%LOCALAPPDATA%`, Start-menu shortcut | must |
| Open | Start the installed app's exe | must |
| Update / Update all | Detect newer Releases, queue updates one at a time, never while the app is running | must |
| Uninstall | Remove the app's folder and shortcut, keep user data unless asked | must |
| Release notes | Show a version's Release body ("What's new") | should |
| Launcher self-update | Banner "Launcher X is available" → Update and restart | should |
| ⋯ menu | Choose version / roll back, open install folder, create desktop shortcut, uninstall | should |
| Tray icon, notifications | Tray menu to open apps; toast on new updates | later |

**Out of scope:** macOS/Linux builds, MSI/WinGet packages, admin installs (the launcher itself ships a per-user Inno Setup `setup.exe`, 2026-12-13), extensions/fonts pages, web build — all present in craft-launcher, not needed here.

## Status
Just an idea — kicked off 2026-12-12. Reference studied: `storytold/craft-launcher` v0.20.7.
