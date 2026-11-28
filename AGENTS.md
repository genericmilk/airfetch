# Agent instructions

## Before running the app

Always run `scripts/reset.sh --force` before launching/executing the app. This wipes userData, caches, logs, preferences, and saved state so the app starts from a clean baseline. Skipping this leaves prior runs' state in place and can mask or fake-fix bugs.

## Building and launching

Always use `scripts/build.sh` (or `scripts/build.sh --dev`) to build and launch the app. It quits any running Airfetch instance first, rebuilds, then opens a single fresh instance. Do not invoke `cargo run` / `target/*/airfetch` directly — that stacks up open copies over a session.

## Testing

Run `cargo test` before calling a change done, and `cargo clippy --all-targets -- -D warnings` plus `cargo fmt --check`. UI behaviour is covered headlessly in `src/ui/tests.rs` (egui_kittest); prefer adding a test there over driving the real window. `tests/fixtures/recorded_cases.jsonl` is recorded output of the original Electron build: never edit it to make a test pass.
