# User flows

1. **First run (user):** open launcher → "Sign in with GitHub" → code shown + browser opens github.com/login/device → approve → library loads from the signed catalog.
2. **Install (user):** library → INSTALL on an app → install-folder dialog (last picked folder, else the launcher's `apps\`; BROWSE… / USE DEFAULT; app goes in `<folder>\<id>\`; INSTALL / CANCEL; updates and reinstalls skip it and stay where the app is) → download (progress) → SHA-256 check → extract → Start-menu shortcut → button becomes OPEN.
3. **Open (user):** OPEN → the app's exe starts; launcher stays or hides to tray (setting).
4. **Update one (user):** badge "UPDATE AVAILABLE" `0.21.1 → 0.22.0` → OPEN 0.21.1 (runs the installed version; the update stays offered) or UPDATE → if the app is running, wait/ask to close → install new version side by side → switch → delete old.
5. **Update all (user):** UPDATE ALL (n) → every update queued → one at a time, others "Waiting for another app…".
6. **What's new (user):** ⋯ or version click → release notes of that version.
7. **Roll back (user):** ⋯ → Choose version → pick older Release → install it.
8. **Uninstall (user):** ⋯ → Uninstall → confirm → folder + shortcut removed (user data kept unless ticked).
9. **Launcher update (user):** banner → UPDATE AND RESTART → launcher replaces itself and reopens.
10. **Publish an app (developer):** push tag in the app repo → Actions builds zip + SHA256SUMS → Release; first time only: add an entry to `catalog/apps.json` → signed by Actions.
11. **Pin / hide (user):** ⋯ → Pin to top (pinned apps listed first, PINNED marker) · ⋯ → Hide App → app leaves the list; toolbar HIDDEN (n) shows hidden apps faded, ⋯ → Show App brings one back. Kept between runs.
12. **Launch options (user):** ⋯ → Launch options… → extra command-line arguments, saved per app, passed on OPEN.
13. **Reinstall (user):** ⋯ → Reinstall → reinstalls the installed version (repair), through the queue.
14. **Links (user):** ⋯ → Website (catalog `website`) · GitHub repository · All releases → opens the browser.
