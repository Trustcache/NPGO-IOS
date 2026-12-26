#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
IOS_DIR="$ROOT_DIR/ios"
BUILD_DIR="$IOS_DIR/build"
DERIVED_DIR="$BUILD_DIR/DerivedData"
PAYLOAD_DIR="$BUILD_DIR/Payload"
# The app's version (Cargo.toml) goes in the file name: NpStop!-Unsigned-4.4.7.ipa
VERSION="$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$ROOT_DIR/Cargo.toml" | head -n 1)"
if [[ -z "$VERSION" ]]; then
  echo "Error: could not read the version from Cargo.toml" >&2
  exit 1
fi
IPA_PATH="$BUILD_DIR/NpStop!-Unsigned-$VERSION.ipa"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "Error: Building an iOS .ipa requires macOS with Xcode installed." >&2
  exit 1
fi

# Apple's tab bar, switches and segmented controls only get the Liquid Glass look when the app
# is built with the iOS 26 SDK (Xcode 26 or newer). If the machine has several Xcodes, use the
# newest release one. DEVELOPER_DIR set by the caller always wins.
if [[ -z "${DEVELOPER_DIR:-}" ]]; then
  newest_xcode="$(ls -d /Applications/Xcode*.app 2>/dev/null | grep -vi 'beta\|candidate\|_rc' | sort -V | tail -n 1 || true)"
  if [[ -n "$newest_xcode" && -d "$newest_xcode/Contents/Developer" ]]; then
    export DEVELOPER_DIR="$newest_xcode/Contents/Developer"
  fi
fi
echo "==> Using $(xcodebuild -version 2>/dev/null | tr '\n' ' ')"

for cmd in cargo rustup xcodebuild xcodegen zip; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    echo "Error: '$cmd' is not installed." >&2
    exit 1
  fi
done

echo "==> Ensuring Rust iOS target aarch64-apple-ios is installed..."
rustup target add aarch64-apple-ios

echo "==> Building Rust static library (aarch64-apple-ios, release)..."
cd "$ROOT_DIR"
cargo rustc --release --target aarch64-apple-ios -p apprewrite-app --crate-type staticlib

echo "==> Generating Xcode project via XcodeGen..."
cd "$IOS_DIR"
xcodegen generate

echo "==> Compiling unsigned iOS app bundle..."
rm -rf "$BUILD_DIR"
mkdir -p "$PAYLOAD_DIR"

xcodebuild \
  -project "$IOS_DIR/NPGo.xcodeproj" \
  -scheme NPGo \
  -configuration Release \
  -sdk iphoneos \
  -arch arm64 \
  -derivedDataPath "$DERIVED_DIR" \
  CODE_SIGN_IDENTITY="" \
  CODE_SIGNING_REQUIRED=NO \
  CODE_SIGNING_ALLOWED=NO \
  build

APP_PATH="$DERIVED_DIR/Build/Products/Release-iphoneos/NPGo.app"
if [[ ! -d "$APP_PATH" ]]; then
  echo "Error: Expected NPGo.app at $APP_PATH" >&2
  exit 1
fi

# `xcodebuild build` leaves every symbol name in the programs (only an archive build strips
# them). Nothing looks them up while the app runs, so drop them: a smaller download and less to
# load at launch. Before signing, because it changes the files.
echo "==> Stripping symbols..."
for binary in "$APP_PATH/NPGo" "$APP_PATH/PlugIns/NPGoWidgets.appex/NPGoWidgets"; do
  if [[ -f "$binary" ]]; then
    before="$(stat -f %z "$binary")"
    xcrun strip "$binary"
    echo "    $(basename "$binary"): $before -> $(stat -f %z "$binary") bytes"
  fi
done

# The widgets share data with the app through an app group, which is an entitlement. An unsigned
# build carries none, so give both bundles an ad-hoc signature that holds it; the sideloading tool
# replaces the signature with its own and keeps the entitlement. A failure only costs the widgets.
echo "==> Adding entitlements (ad-hoc signature, replaced when sideloaded)..."
if [[ -d "$APP_PATH/PlugIns/NPGoWidgets.appex" ]]; then
  codesign --force --sign - --timestamp=none \
    --entitlements "$IOS_DIR/Widgets/NPGoWidgets.entitlements" \
    "$APP_PATH/PlugIns/NPGoWidgets.appex" || echo "warning: could not sign the widget extension"
fi
codesign --force --sign - --timestamp=none \
  --entitlements "$IOS_DIR/NPGo/NPGo.entitlements" \
  "$APP_PATH" || echo "warning: could not sign the app"

echo "==> Packaging unsigned IPA..."
cp -R "$APP_PATH" "$PAYLOAD_DIR/NPGo.app"
cd "$BUILD_DIR"
zip -9 -qry "$IPA_PATH" Payload

echo "==> Done! Unsigned IPA created at:"
echo "    $IPA_PATH"
