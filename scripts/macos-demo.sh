#!/bin/sh
# Development-only bundle, so macOS can address each example as a separate application.
set -eu
cd "$(dirname "$0")/.."
profile=debug
if [ "${1:-}" = --release ]; then
    profile=release
    shift
fi
name=${1:-todo}
case "$name" in
    todo|editor|tools|orders) ;;
    *) echo "Expected todo, editor, tools or orders" >&2; exit 2 ;;
esac
if [ "$profile" = release ]; then
    cargo build --release --locked -p ui-demos --features desktop --bin ui-demos
else
    cargo build --locked -p ui-demos --features desktop --bin ui-demos
fi
base="${CARGO_TARGET_DIR:-target}/$profile"
out="$base/UI-$name.app/Contents"
mkdir -p "$out/MacOS"
cp -f "$base/ui-demos" "$out/MacOS/$name.new"
mv "$out/MacOS/$name.new" "$out/MacOS/$name"
cat >"$out/Info.plist" <<END
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>local.ui.demo.$name</string>
<key>CFBundleName</key><string>UI-$name</string>
<key>CFBundleExecutable</key><string>$name</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
END
printf '%s\n' "${out%/Contents}"
