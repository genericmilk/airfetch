# Airfetch

Cross-platform video & audio downloader: a queue-driven front end for
[yt-dlp](https://github.com/yt-dlp/yt-dlp) with projects, history, settings,
and an onboarding flow that installs the engine on first launch.

Written in Rust with a native [egui](https://github.com/emilk/egui) UI
(it was an Electron + Vue app up to v0.1.5; see [docs/DECISIONS.md](docs/DECISIONS.md)).

## Running

```sh
scripts/reset.sh --force   # required before launching: start from a clean baseline
scripts/build.sh           # release build, quits any running copy, launches
scripts/build.sh --dev     # debug build with verbose logging (AIRFETCH_DEV=1)
scripts/build.sh --bundle  # launch a local macOS app bundle
```

## Testing

```sh
cargo test                                   # unit, recorded-behaviour and headless UI tests
cargo test real_download -- --ignored        # real yt-dlp download (network)
AIRFETCH_SNAPSHOT_DIR=/tmp/shots cargo test render_screens -- --ignored   # PNGs of key screens
```

`tests/fixtures/recorded_cases.jsonl` holds outputs recorded from the
original Electron `main.js` (argument builder, tokenizer, message
sanitizer, …); the Rust port must reproduce every one.

## Packaging and releases

```sh
cargo install cargo-packager --locked
cargo packager --release      # dist/: .app + .dmg / .deb + .AppImage / NSIS .exe
scripts/release.sh --build    # package, tag, write latest.json, publish to GitHub
```

Self-update uses signed `latest.json` manifests on GitHub releases. Generate
a key pair once with `cargo packager signer generate`, then build with
`AIRFETCH_UPDATER_PUBKEY=<public key>` and package with
`CARGO_PACKAGER_SIGN_PRIVATE_KEY` (+ `_PASSWORD`) set.

## Layout

- `src/core/` — everything the Electron main process did:
  - `manager.rs` — jobs, the concurrency queue, projects, history, yt-dlp
    child processes and their `[AFPROG]/[AFMETA]/[AFFILE]` progress markers.
  - `args.rs` — the yt-dlp command line (formats, cookies, impersonation, …).
  - `ytdlp.rs` — locating, probing, installing and staging engine upgrades.
  - `cookies.rs` — Safari Full Disk Access check; Arc/Dia cookie decryption
    (macOS Keychain + AES) into Netscape cookie files.
  - `app_update.rs` — app self-update; `platform.rs` — notifications,
    Finder/Explorer, clipboard, dialogs; `model.rs` — the `prefs.json` schema.
- `src/ui/` — the egui front end: toolbar and project switcher, the
  virtualised job/history list with blurred-thumbnail progress backdrops,
  settings and onboarding sheets.
- `src/core/browsers.rs` — finds installed browsers (app and profile folders
  only, never cookies) so setup can suggest the one used most recently.
- Settings show everyday choices by default. **Advanced options** (saved in
  prefs) reveals file naming, formats, subtitles, network limits and extra
  yt-dlp arguments.
- `assets/` — app and browser icons; `build/` — packaging icons.

State lives in `prefs.json` in the same folder the Electron build used
(`~/Library/Application Support/Airfetch` on macOS, `~/.config/Airfetch`
on Linux, `%APPDATA%\Airfetch` on Windows), so existing history and
settings carry over.
