# Rust port: decisions

The Electron + Vue app (v0.1.5, commit `7a39c4d`) was rewritten as a pure
Rust app. These records explain the choices; the original code is in git
history for reference.

## ADR-001: Native egui UI, no web view
Status: accepted (2026-11-28)
Context: The owner chose a pure Rust native UI over Tauri + the existing Vue renderer.
Decision: eframe/egui 0.37 with the glow renderer. Widgets that the CSS styled specially (rows, badges, segmented control, toggles, sheets) are custom-painted to match `styles.css` tokens; SF Pro/SF Mono are loaded from the system on macOS at the CSS weights.
Consequences: No Chromium/Node runtime (7 MB DMG vs ~100 MB). Every Vue component was rebuilt by hand, so visuals are close but not pixel-identical.

## ADR-002: Port behaviour first, verified against recordings
Status: accepted (2026-11-28)
Context: `main.js` holds the product logic (argument builder, progress parsing, queue, projects, cookies).
Decision: Port it function by function with its structure and quirks intact. Outputs of the original's pure helpers on 650 generated inputs are recorded in `tests/fixtures/recorded_cases.jsonl` and replayed in `cargo test`. The Electron regression tests were ported as Rust tests (projects migration, project scoping, rename/delete guards, Safari states, public fallback).
Consequences: Known quirks are preserved, e.g. the 3 s SIGKILL fallback only fires when the first signal could not be delivered (Node's `child.killed` semantics).

## ADR-003: Keep the on-disk format and location
Status: accepted (2026-11-28)
Context: Existing installs keep history and settings in `<config dir>/Airfetch/prefs.json`.
Decision: Same folder and the same JSON keys and shape. Unknown keys are preserved, wrong-typed values fall back per field instead of failing the whole file, and the legacy `history.json` migration still runs.
Consequences: Users upgrading from Electron keep their projects, history and settings. eframe's own persistence is off so nothing else is written into that folder.

## ADR-004: cargo-packager for bundles and self-update
Status: accepted (2026-11-28)
Context: electron-builder and electron-updater are gone.
Decision: `cargo packager` builds `.app`/`.dmg`, `.deb`/AppImage and NSIS. Self-update uses cargo-packager-updater with a signed `latest.json` on GitHub releases, which `scripts/release.sh` writes. The public key is baked in at build time from `AIRFETCH_UPDATER_PUBKEY`. States match electron-updater's (checking → downloading → downloaded, install on "Restart now" or on quit).
Consequences: Releases need a signing key pair (`cargo packager signer generate`). A build without the key reports "can't self-update" in About. The Windows portable `.exe` target is dropped.

## Behaviour differences from the Electron build

- **No macOS vibrancy.** Window translucency would need `unsafe` Objective-C to reparent winit's view under an `NSVisualEffectView`. The macOS window uses the flat palette Linux/Windows already had.
- **Closing the window quits the app** and stops running downloads. Electron kept the process alive on macOS after the last window closed.
- **Safari Full Disk Access message (dev builds):** names "your terminal" instead of "Electron", since that's the process macOS asks about when the binary is run from a shell.
- **Windows:** yt-dlp is spawned without a console window.
- **Cross-volume engine install:** the downloaded yt-dlp is copied when a plain rename fails across volumes (Node would have failed with `EXDEV`).
- **Unused IPC dropped:** `buildCommandPreview`, `fileExists` and `openReleasePage` were never called by the renderer and were not ported.
- **Notification clicks** work on macOS and Linux. Windows toasts have no click callback.
