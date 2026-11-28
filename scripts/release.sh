#!/usr/bin/env bash
# Cut a GitHub release for Airfetch and upload installer artifacts.
#
# Usage:
#   scripts/release.sh                  # release the version in Cargo.toml (vX.Y.Z),
#                                       # using the artifacts already in dist/
#   scripts/release.sh --build          # run `cargo packager --release` on this host first
#   scripts/release.sh --version 0.2.0  # release a specific version (also rewrites
#                                       # Cargo.toml before tagging if it differs)
#   scripts/release.sh --notes-file FILE
#                                       # use custom release notes; defaults to a
#                                       # generated changelog from `git log`
#   scripts/release.sh --draft          # publish as a draft (review on GitHub before
#                                       # going public)
#   scripts/release.sh --dry-run        # show what would happen, don't push or call gh
#
# Notes
# ─────
# • Requires `gh` authenticated against github.com/genericmilk/airfetch.
# • Requires a clean git working tree on `main` (the tag is cut from HEAD).
# • If --build is omitted, dist/ must already contain the per-platform artifacts
#   for the version being released. `cargo packager --release` produces them.
# • Build each platform on its own host (macOS: .dmg + .app.tar.gz, Linux:
#   .AppImage + .deb, Windows: NSIS setup .exe) and copy the outputs into dist/.
#   The script uploads whatever it finds for the version.
# • Self-update: set CARGO_PACKAGER_SIGN_PRIVATE_KEY (and _PASSWORD) when
#   packaging so every updatable artifact gets a .sig, and build with
#   AIRFETCH_UPDATER_PUBKEY set to the matching public key. The script writes
#   dist/latest.json from the .sig files; the app reads it from
#   releases/latest/download/latest.json. Generate a key pair once with
#   `cargo packager signer generate`.

set -euo pipefail

cd "$(dirname "$0")/.."

REPO="genericmilk/airfetch"
DO_BUILD=0
DRY_RUN=0
DRAFT=0
VERSION_OVERRIDE=""
NOTES_FILE=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    -b|--build)        DO_BUILD=1; shift ;;
    -n|--dry-run)      DRY_RUN=1; shift ;;
    -d|--draft)        DRAFT=1; shift ;;
    -v|--version)      VERSION_OVERRIDE="$2"; shift 2 ;;
       --notes-file)   NOTES_FILE="$2"; shift 2 ;;
    -h|--help)         sed -n '2,30p' "$0"; exit 0 ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
done

# ── prerequisites ─────────────────────────────────────────────────────────
if ! command -v gh >/dev/null 2>&1; then
  echo "error: 'gh' (GitHub CLI) not found. Install it first." >&2
  exit 1
fi
gh auth status >/dev/null 2>&1 || {
  echo "error: gh is not authenticated. Run 'gh auth login'." >&2
  exit 1
}

# ── resolve version ───────────────────────────────────────────────────────
PKG_VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
if [[ -n "$VERSION_OVERRIDE" ]]; then
  TARGET_VERSION="${VERSION_OVERRIDE#v}"
else
  TARGET_VERSION="$PKG_VERSION"
fi
TAG="v${TARGET_VERSION}"

if [[ "$TARGET_VERSION" != "$PKG_VERSION" ]]; then
  echo "Updating Cargo.toml: $PKG_VERSION → $TARGET_VERSION"
  if [[ $DRY_RUN -eq 0 ]]; then
    sed -i.bak "0,/^version = \".*\"/s//version = \"$TARGET_VERSION\"/" Cargo.toml 2>/dev/null \
      || sed -i.bak "1,/^version = /s/^version = \".*\"/version = \"$TARGET_VERSION\"/" Cargo.toml
    rm -f Cargo.toml.bak
    cargo update --workspace --offline >/dev/null 2>&1 || true
  fi
fi

# ── refuse dirty trees and existing tags ──────────────────────────────────
# We allow Cargo.toml/Cargo.lock to be dirty (the version bump above may have
# just modified them). Anything else is operator error.
if ! git diff --quiet -- ':!Cargo.toml' ':!Cargo.lock' || ! git diff --cached --quiet -- ':!Cargo.toml' ':!Cargo.lock'; then
  echo "error: working tree has unstaged/staged changes outside Cargo.toml/Cargo.lock." >&2
  echo "Commit or stash them before releasing." >&2
  git status --short >&2
  exit 1
fi

if git rev-parse "$TAG" >/dev/null 2>&1; then
  echo "error: tag $TAG already exists locally. Delete it or pick another version." >&2
  exit 1
fi
if gh release view "$TAG" --repo "$REPO" >/dev/null 2>&1; then
  echo "error: release $TAG already exists on GitHub." >&2
  exit 1
fi

# ── (optional) build ──────────────────────────────────────────────────────
if [[ $DO_BUILD -eq 1 ]]; then
  echo "Running 'cargo packager --release'…"
  if [[ $DRY_RUN -eq 0 ]]; then
    if [[ -z "${AIRFETCH_UPDATER_PUBKEY:-}" ]]; then
      echo "warning: AIRFETCH_UPDATER_PUBKEY is not set; this build won't be able to self-update." >&2
    fi
    cargo packager --release
  fi
fi

# ── collect artifacts ─────────────────────────────────────────────────────
DIST_DIR="dist"
if [[ ! -d "$DIST_DIR" ]]; then
  echo "error: $DIST_DIR not found. Run with --build or run 'cargo packager --release' first." >&2
  exit 1
fi

# cargo-packager names the .app archive without version or arch; give it
# both so builds from several Macs can share one release.
ARCH="$(uname -m)"; [[ "$ARCH" == "arm64" ]] && ARCH="aarch64"
if [[ -f "$DIST_DIR/Airfetch.app.tar.gz" ]]; then
  run_mv() { if [[ $DRY_RUN -eq 1 ]]; then echo "DRY: mv $1 $2"; else mv "$1" "$2"; fi; }
  run_mv "$DIST_DIR/Airfetch.app.tar.gz" "$DIST_DIR/Airfetch_${TARGET_VERSION}_${ARCH}.app.tar.gz"
  [[ -f "$DIST_DIR/Airfetch.app.tar.gz.sig" ]] && \
    run_mv "$DIST_DIR/Airfetch.app.tar.gz.sig" "$DIST_DIR/Airfetch_${TARGET_VERSION}_${ARCH}.app.tar.gz.sig"
fi

# User-facing installers, plus the self-update archives and their signatures.
# Globs use the version being released so a stale older build isn't attached.
shopt -s nullglob
ARTIFACTS=(
  "$DIST_DIR"/Airfetch_"${TARGET_VERSION}"_*.dmg
  "$DIST_DIR"/Airfetch_"${TARGET_VERSION}"_*.app.tar.gz
  "$DIST_DIR"/airfetch_"${TARGET_VERSION}"_*.AppImage
  "$DIST_DIR"/airfetch_"${TARGET_VERSION}"_*.deb
  "$DIST_DIR"/Airfetch_"${TARGET_VERSION}"_*-setup.exe
)
SIGS=("$DIST_DIR"/*"${TARGET_VERSION}"*.sig)
shopt -u nullglob

# ── self-update manifest ─────────────────────────────────────────────────
# One entry per signed updatable artifact: <os>-<arch> → url/signature/format.
if [[ ${#SIGS[@]} -gt 0 ]]; then
  BASE_URL="https://github.com/${REPO}/releases/download/${TAG}"
  {
    printf '{\n  "version": "%s",\n  "pub_date": "%s",\n  "platforms": {' \
      "$TARGET_VERSION" "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
    first=1
    for sig in "${SIGS[@]}"; do
      file="${sig%.sig}"; base="$(basename "$file")"
      case "$base" in
        *_aarch64.app.tar.gz) key="macos-aarch64"; fmt="app" ;;
        *_x86_64.app.tar.gz)  key="macos-x86_64";  fmt="app" ;;
        *.AppImage)           key="linux-x86_64";  fmt="appimage" ;;
        *-setup.exe)          key="windows-x86_64"; fmt="nsis" ;;
        *) continue ;;
      esac
      [[ $first -eq 1 ]] || printf ','
      first=0
      printf '\n    "%s": { "url": "%s/%s", "signature": "%s", "format": "%s" }' \
        "$key" "$BASE_URL" "$base" "$(tr -d '\n' < "$sig")" "$fmt"
    done
    printf '\n  }\n}\n'
  } > "$DIST_DIR/latest.json"
  ARTIFACTS+=("$DIST_DIR/latest.json")
else
  echo "warning: no .sig files in $DIST_DIR — the release won't offer a self-update." >&2
fi

EXISTING=()
for f in "${ARTIFACTS[@]}"; do
  [[ -f "$f" ]] && EXISTING+=("$f")
done

if [[ ${#EXISTING[@]} -eq 0 ]]; then
  echo "error: no matching artifacts found in $DIST_DIR for version $TARGET_VERSION." >&2
  echo "Expected names like Airfetch_${TARGET_VERSION}_aarch64.dmg." >&2
  exit 1
fi

echo "Release artifacts to upload:"
for f in "${EXISTING[@]}"; do echo "  • $f"; done

# ── release notes ─────────────────────────────────────────────────────────
NOTES_PATH=""
if [[ -n "$NOTES_FILE" ]]; then
  if [[ ! -f "$NOTES_FILE" ]]; then
    echo "error: --notes-file $NOTES_FILE not found." >&2
    exit 1
  fi
  NOTES_PATH="$NOTES_FILE"
else
  PREV_TAG="$(git tag --sort=-v:refname | head -n 1 || true)"
  TMP_NOTES="$(mktemp)"
  {
    echo "## Airfetch $TAG"
    echo
    if [[ -n "$PREV_TAG" ]]; then
      echo "### Changes since $PREV_TAG"
      git log "${PREV_TAG}..HEAD" --pretty=format:'- %s' --no-merges || true
    else
      echo "Initial public release."
    fi
    echo
    echo "### Downloads"
    echo
    echo "| Platform | File |"
    echo "| --- | --- |"
    for f in "${EXISTING[@]}"; do
      base="$(basename "$f")"
      case "$base" in
        *_aarch64.dmg)            echo "| macOS (Apple Silicon) | $base |" ;;
        *_x64.dmg|*_x86_64.dmg)   echo "| macOS (Intel) | $base |" ;;
        *-setup.exe)              echo "| Windows installer | $base |" ;;
        *.AppImage)               echo "| Linux AppImage | $base |" ;;
        *.deb)                    echo "| Linux .deb | $base |" ;;
        *) ;;
      esac
    done
  } > "$TMP_NOTES"
  NOTES_PATH="$TMP_NOTES"
fi

echo
echo "Release notes:"
echo "──────────────"
cat "$NOTES_PATH"
echo "──────────────"

# ── commit + tag + push ───────────────────────────────────────────────────
COMMIT_NEEDED=0
if ! git diff --quiet -- Cargo.toml Cargo.lock || ! git diff --cached --quiet -- Cargo.toml Cargo.lock; then
  COMMIT_NEEDED=1
fi

run() {
  if [[ $DRY_RUN -eq 1 ]]; then
    echo "DRY: $*"
  else
    "$@"
  fi
}

if [[ $COMMIT_NEEDED -eq 1 ]]; then
  run git add Cargo.toml Cargo.lock
  run git commit -m "Release ${TAG}"
fi

run git tag -a "$TAG" -m "Release ${TAG}"
run git push origin HEAD
run git push origin "$TAG"

# ── create release ────────────────────────────────────────────────────────
GH_FLAGS=(--repo "$REPO" --title "Airfetch $TAG" --notes-file "$NOTES_PATH")
if [[ $DRAFT -eq 1 ]]; then GH_FLAGS+=(--draft); fi

if [[ $DRY_RUN -eq 1 ]]; then
  echo "DRY: gh release create $TAG ${GH_FLAGS[*]} ${EXISTING[*]}"
else
  gh release create "$TAG" "${GH_FLAGS[@]}" "${EXISTING[@]}"
fi

echo
echo "Done. Release: https://github.com/${REPO}/releases/tag/${TAG}"
