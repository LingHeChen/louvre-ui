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
package=ui-demos
binary=ui-demos
case "$name" in
    todo|editor|tools|orders) ;;
    workbench) package=luau-ui-cli; binary=luau-ui ;;
    *) echo "Expected todo, editor, tools, orders or workbench" >&2; exit 2 ;;
esac
if [ "$profile" = release ]; then
    cargo build --release --locked -p "$package" --features desktop --bin "$binary"
else
    cargo build --locked -p "$package" --features desktop --bin "$binary"
fi
base="${CARGO_TARGET_DIR:-target}/$profile"
out="$base/UI-$name.app/Contents"
mkdir -p "$out/MacOS"
cp -f "$base/$binary" "$out/MacOS/$name.new"
mv "$out/MacOS/$name.new" "$out/MacOS/$name"
if [ "$name" = workbench ]; then
    app="$out/Resources/app"
    mkdir -p "$app"
    cp -R examples/workbench/src examples/workbench/plugins examples/workbench/*.json "$app/"
    "$base/$binary" sdk "$app"
    "$base/$binary" check "$app" >&2
fi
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
