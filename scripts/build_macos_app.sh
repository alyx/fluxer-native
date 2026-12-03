#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
set -euo pipefail

if [[ "$(uname -s)" != Darwin ]]; then
    echo "Build the Fluxer Native app bundle on macOS." >&2
    exit 1
fi

native_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
target_dir="${CARGO_TARGET_DIR:-$native_root/target}"
mkdir -p "$target_dir"
target_dir="$(cd -- "$target_dir" && pwd)"
bundle="$target_dir/macos/Fluxer Native.app"

cargo build --manifest-path "$native_root/Cargo.toml" --locked \
    --target-dir "$target_dir" -p fluxer-desktop

mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
executable="$bundle/Contents/MacOS/fluxer-desktop"
install -m 755 "$target_dir/debug/fluxer-desktop" "$executable"
cp "$native_root/packaging/macos/Info.plist" "$bundle/Contents/Info.plist"
cp "$native_root/upstream/fluxer/fluxer_desktop/build_resources/icons-stable/_compiled/AppIcon.icns" \
    "$bundle/Contents/Resources/AppIcon.icns"

sign_identity="${FLUXER_MACOS_SIGN_IDENTITY:--}"
decoder="$(otool -L "$executable" | sed -n 's/^[[:space:]]*\(.*\/libfluxer_file_playback\.dylib\) (compatibility version .*$/\1/p')"
frameworks="$bundle/Contents/Frameworks"
if [[ -n "$decoder" ]]; then
    mkdir -p "$frameworks"
    install -m 755 "$decoder" "$frameworks/libfluxer_file_playback.dylib"
    install_name_tool -change "$decoder" \
        "@executable_path/../Frameworks/libfluxer_file_playback.dylib" "$executable"
    codesign --force --sign "$sign_identity" "$frameworks/libfluxer_file_playback.dylib"
else
    rm -f "$frameworks/libfluxer_file_playback.dylib"
fi
codesign --force --sign "$sign_identity" "$bundle"
codesign --verify --deep --strict "$bundle"
printf '%s\n' "$bundle"
