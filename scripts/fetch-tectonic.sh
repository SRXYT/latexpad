#!/usr/bin/env bash
# Fetch the Tectonic build that ships inside the installers.
#
# Tauri's sidecar bundler expects the binary to be named
# `latexpad-tectonic-<target-triple>` inside `src-tauri/binaries/`. This script
# downloads the pinned upstream release, checks its SHA-256, and installs it
# under that name. The binary is not committed: it is ~30 MB and would make
# every clone pay for it.
#
# Usage:
#   scripts/fetch-tectonic.sh linux            # x86_64 Linux (musl, static)
#   scripts/fetch-tectonic.sh windows          # x86_64 Windows (MSVC)
#   scripts/fetch-tectonic.sh macos-universal  # Intel + Apple Silicon, needs lipo
#
# The upstream tag is `tectonic@0.17.0`; `%40` is the `@` in a URL path.
set -euo pipefail

VERSION=0.17.0
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DEST="$ROOT/tauri/src-tauri/binaries"
BASE="https://github.com/tectonic-typesetting/tectonic/releases/download/tectonic%40$VERSION"

# Pinned digests, from the release API. Bump these together with VERSION.
SHA_LINUX=8533d07f9ccbd7a65824b9e0459041bca34af1eb33daba48f59215593753a3b7
SHA_WINDOWS=f61ce51f0b0ade1015b7de7ef368541c5424e9756ecbd0d7af97d6d48030845f
SHA_MAC_ARM=a3f1cac7c5678f01661a92212f58480ae3b0634115d880dbc59e2953ded45667
SHA_MAC_INTEL=7c90ef5b6ddb1eb1937e4337add5237b79338e4b9676459fa91187d24d6cdf80

mkdir -p "$DEST"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

fetch() { # url file expected-sha
    curl -fsSL --retry 3 --retry-delay 2 -o "$2" "$1"
    actual=$(sha256 "$2")
    if [ "$actual" != "$3" ]; then
        echo "checksum mismatch for $(basename "$2"):" >&2
        echo "  expected $3" >&2
        echo "  actual   $actual" >&2
        exit 1
    fi
}

case "${1:-}" in
    linux)
        asset="tectonic-$VERSION-x86_64-unknown-linux-musl.tar.gz"
        fetch "$BASE/$asset" "$TMP/$asset" "$SHA_LINUX"
        tar xzf "$TMP/$asset" -C "$TMP"
        install -m 755 "$TMP/tectonic" "$DEST/latexpad-tectonic-x86_64-unknown-linux-gnu"
        echo "installed $DEST/latexpad-tectonic-x86_64-unknown-linux-gnu"
        ;;
    windows)
        asset="tectonic-$VERSION-x86_64-pc-windows-msvc.zip"
        fetch "$BASE/$asset" "$TMP/$asset" "$SHA_WINDOWS"
        if command -v unzip >/dev/null 2>&1; then
            unzip -q "$TMP/$asset" -d "$TMP/win"
        else
            # bsdtar reads zip archives; GNU tar does not.
            tar xf "$TMP/$asset" -C "$TMP/win" 2>/dev/null || {
                echo "need unzip or bsdtar to extract the Windows build" >&2
                exit 1
            }
        fi
        install -m 755 "$TMP/win/tectonic.exe" "$DEST/latexpad-tectonic-x86_64-pc-windows-msvc.exe"
        echo "installed $DEST/latexpad-tectonic-x86_64-pc-windows-msvc.exe"
        ;;
    macos-universal)
        mkdir -p "$TMP/arm" "$TMP/intel"
        arm="tectonic-$VERSION-aarch64-apple-darwin.tar.gz"
        intel="tectonic-$VERSION-x86_64-apple-darwin.tar.gz"
        fetch "$BASE/$arm" "$TMP/$arm" "$SHA_MAC_ARM"
        fetch "$BASE/$intel" "$TMP/$intel" "$SHA_MAC_INTEL"
        tar xzf "$TMP/$arm" -C "$TMP/arm"
        tar xzf "$TMP/$intel" -C "$TMP/intel"
        # A universal build compiles both architectures separately, and each
        # cargo build script asks for the sidecar named after its own triple.
        # The lipo'd file is what the bundler then puts in the .app.
        install -m 755 "$TMP/arm/tectonic" "$DEST/latexpad-tectonic-aarch64-apple-darwin"
        install -m 755 "$TMP/intel/tectonic" "$DEST/latexpad-tectonic-x86_64-apple-darwin"
        lipo -create -output "$DEST/latexpad-tectonic-universal-apple-darwin" \
            "$TMP/arm/tectonic" "$TMP/intel/tectonic"
        chmod 755 "$DEST/latexpad-tectonic-universal-apple-darwin"
        echo "installed $DEST/latexpad-tectonic-{aarch64,x86_64,universal}-apple-darwin"
        ;;
    *)
        echo "usage: $0 {linux|windows|macos-universal}" >&2
        exit 2
        ;;
esac
