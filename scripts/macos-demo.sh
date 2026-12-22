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
package=louvre-demos
binary=louvre-demos
case "$name" in
    todo) label=Todo ;;
    editor) label=Editor ;;
    tools) label=Tools ;;
    orders) label=Orders ;;
    workbench) label=Workbench; package=louvre-cli; binary=louvre-ui ;;
    *) echo "Expected todo, editor, tools, orders or workbench" >&2; exit 2 ;;
esac
if [ "$profile" = release ]; then
    cargo build --release --locked -p "$package" --features desktop --bin "$binary"
else
    cargo build --locked -p "$package" --features desktop --bin "$binary"
fi
base="${CARGO_TARGET_DIR:-target}/$profile"
display="Louvre UI - $label"
out="$base/$display.app/Contents"
mkdir -p "$out/MacOS"
cp -f "$base/$binary" "$out/MacOS/$name.new"
mv "$out/MacOS/$name.new" "$out/MacOS/$name"
if [ "$name" = workbench ]; then
    app="$out/Resources/app"
    mkdir -p "$app"
    cp -R examples/workbench/src examples/workbench/plugins examples/workbench/louvre.toml examples/workbench/plugins.json "$app/"
    "$base/$binary" sdk "$app"
    "$base/$binary" check "$app" >&2
fi
cat >"$out/Info.plist" <<END
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>local.louvre-ui.demo.$name</string>
<key>CFBundleName</key><string>Louvre UI</string>
<key>CFBundleDisplayName</key><string>$display</string>
<key>CFBundleExecutable</key><string>$name</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
END
printf '%s\n' "${out%/Contents}"
