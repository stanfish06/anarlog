# Build the GPUI desktop app from this checkout, install it into /Applications, and install
# its bundled CLI the way the app's Developers settings does. Run with `nix run` from the repo.
# Mirrors the macOS steps in .github/workflows/desktop_cd.yaml, without Developer ID signing,
# notarization, updater signatures, or the meeting-capture helpers.

# Options (environment variables)
CHANNEL="${ANARLOG_CHANNEL:-staging}"                  # staging | nightly | stable; picks the app's data folder, see apps/desktop-gpui/README.md
INSTALL_DIR="${ANARLOG_INSTALL_DIR:-/Applications}"    # where the .app goes
SKIP_CLI="${ANARLOG_SKIP_CLI:-0}"                      # 1 to skip the CLI install

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "install-desktop only supports macOS" >&2
  exit 1
fi

ROOT="$(git rev-parse --show-toplevel 2>/dev/null || true)"
if [[ -z "$ROOT" || ! -f "$ROOT/apps/desktop-gpui/packaging/bundle.py" ]]; then
  echo "Run this from inside the anarlog checkout" >&2
  exit 1
fi

case "$CHANNEL" in
  staging) PRODUCT="Anarlog Staging"; COMMAND="anarlog-staging" ;;
  nightly) PRODUCT="Anarlog Nightly"; COMMAND="anarlog-nightly" ;;
  stable) PRODUCT="Anarlog"; COMMAND="anarlog" ;;
  *)
    echo "ANARLOG_CHANNEL must be staging, nightly, or stable (got $CHANNEL)" >&2
    exit 1
    ;;
esac
if [[ "$CHANNEL" != "staging" ]]; then
  echo "warning: $CHANNEL opens the $CHANNEL app's real data and checks its release update feed" >&2
fi

case "$(uname -m)" in
  arm64) TARGET="aarch64-apple-darwin" ;;
  x86_64) TARGET="x86_64-apple-darwin" ;;
  *)
    echo "Unsupported architecture $(uname -m)" >&2
    exit 1
    ;;
esac

VERSION="${APP_VERSION:-0.0.0-local+$(git -C "$ROOT" rev-parse --short HEAD)}"
GPUI="$ROOT/apps/desktop-gpui"
APP_NAME="$PRODUCT.app"
INSTALLED_APP="$INSTALL_DIR/$APP_NAME"

# Replacing a running bundle breaks the running process; ask instead of killing it.
if pgrep -f "$INSTALLED_APP/Contents/MacOS/" >/dev/null; then
  echo "$PRODUCT is running. Quit it and run this again." >&2
  exit 1
fi

export SDKROOT="${SDKROOT:-$(xcrun --sdk macosx --show-sdk-path)}"

echo "==> [1/5] CLI and Chrome host sidecars ($TARGET)"
(cd "$ROOT" && TARGET_TRIPLE="$TARGET" cargo xtask prepare-binaries)

echo "==> [2/5] Release build: channel $CHANNEL, version $VERSION"
(cd "$GPUI" && ANARLOG_CHANNEL="$CHANNEL" APP_VERSION="$VERSION" cargo build --locked --release --target "$TARGET")

echo "==> [3/5] Bundle $APP_NAME"
(cd "$GPUI" && python3 packaging/bundle.py bundle --channel "$CHANNEL" --target "$TARGET" \
  --version "$VERSION" --binary "target/$TARGET/release/desktop-gpui" --bundles app --no-sign)
BUNDLE_DIR="$GPUI/target/packaging.noindex/$TARGET/release/bundle"
APP="$BUNDLE_DIR/macos/$APP_NAME"

# Ad-hoc signature, inside-out as bundle.py signs. No hardened runtime: library validation
# would reject the ad-hoc signed cloudsync.dylib, which has no team ID.
echo "==> [4/5] Ad-hoc sign and verify"
shopt -s nullglob
MAIN_EXE="$(/usr/libexec/PlistBuddy -c "Print :CFBundleExecutable" "$APP/Contents/Info.plist")"
for path in "$APP"/Contents/Frameworks/* "$APP"/Contents/MacOS/*; do
  [[ "$(basename "$path")" == "$MAIN_EXE" ]] && continue
  codesign --force --sign - "$path"
done
codesign --force --sign - --entitlements "$GPUI/packaging/Entitlements.plist" "$APP"
codesign --verify --strict "$APP"
(cd "$GPUI" && python3 packaging/bundle.py verify --channel "$CHANNEL" --target "$TARGET" \
  --version "$VERSION" --bundles app --no-sign "$BUNDLE_DIR")

echo "==> [5/5] Install"
rm -rf "$INSTALLED_APP"
ditto "$APP" "$INSTALLED_APP"
echo "Installed $INSTALLED_APP"

if [[ "$SKIP_CLI" != "1" ]]; then
  # Same layout as DeveloperTools::install_cli (apps/desktop-gpui/src/product/local/developers.rs),
  # so the app's Developers settings sees this CLI as installed.
  BIN_DIR="$HOME/.local/bin"
  MANAGED="$BIN_DIR/.anarlog-cli/$COMMAND/$VERSION"
  LINK="$BIN_DIR/$COMMAND"
  mkdir -p "$(dirname "$MANAGED")"
  cp "$INSTALLED_APP/Contents/MacOS/anarlog-cli" "$MANAGED"
  chmod +x "$MANAGED"
  if [[ -e "$LINK" && ! -L "$LINK" ]]; then
    echo "warning: $LINK is a regular file, not replacing it; the CLI is at $MANAGED" >&2
  else
    ln -sfn "$MANAGED" "$LINK"
    echo "Installed CLI: $LINK -> $MANAGED"
  fi
  case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *) echo "note: $BIN_DIR is not on PATH" >&2 ;;
  esac
fi
