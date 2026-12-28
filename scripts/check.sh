#!/bin/sh
# Run from any working directory. No sibling checkout is required.
set -eu
cd "$(dirname "$0")/.."
mode=${1:---desktop}
case "$mode" in
    --core) set -- -p louvre-native -p louvre-sqlite -p louvre-regex -p louvre-csv -p louvre-ui -p louvre-plugins -p louvre-cli -p louvre-demos ;;
    --desktop) set -- --workspace --all-features ;;
    *) echo "usage: scripts/check.sh [--core|--desktop]" >&2; exit 2 ;;
esac

if [ -z "${LUAU_ANALYZE:-}" ] && command -v luau-analyze >/dev/null 2>&1; then
    LUAU_ANALYZE=$(command -v luau-analyze)
fi
if [ -n "${LUAU_ANALYZE:-}" ]; then
    case "$LUAU_ANALYZE" in
        /*) ;;
        */*) LUAU_ANALYZE="$PWD/$LUAU_ANALYZE" ;;
    esac
    export LUAU_ANALYZE
fi

cargo fmt --all -- --check
deps=$(cargo tree --locked -p louvre-ui --edges normal,build --prefix none --format '{p}')
if printf '%s\n' "$deps" | grep -E '^(gpui|louvre-gpui|louvre-plugins|louvre-cli|louvre-demos|egui|accesskit) '; then
    echo "unexpected desktop or demo dependency in the core library" >&2
    exit 1
fi
tools=$(cargo tree --locked -p louvre-cli --edges normal,build --prefix none --format '{p}')
if printf '%s\n' "$tools" | grep -E '^(gpui|louvre-gpui|accesskit) '; then
    echo "unexpected native dependency in headless tools" >&2
    exit 1
fi
cargo clippy --locked "$@" --all-targets -- -D warnings
cargo test --locked "$@"

# Compile the example as the only member of an independent Cargo workspace.
# Reuse the versions already fetched by the commands above.
out=target/consumer
mkdir -p "$out/src"
cp crates/core/examples/embedded.rs "$out/src/main.rs"
cp crates/core/examples/embedded.luau "$out/src/"
cp Cargo.lock "$out/"
cat > "$out/Cargo.toml" <<'TOML'
[workspace]
[package]
name = "example-consumer"
version = "0.0.0"
edition = "2024"
publish = false

[dependencies]
louvre-ui = { path = "../../crates/core" }

[profile.dev]
debug = 0
incremental = false
TOML
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}" cargo run --offline --manifest-path "$out/Cargo.toml"

# Embed the plugin catalog in a second external host with no CLI or backend.
plugin_out=target/plugin-consumer
mkdir -p "$plugin_out/src"
cp crates/plugins/examples/plugin_host.rs "$plugin_out/src/main.rs"
cp Cargo.lock "$plugin_out/"
sed -e 's/example-consumer/plugin-consumer/g' -e '/^\[dependencies\]/a\
louvre-plugins = { path = "../../crates/plugins" }
' "$out/Cargo.toml" > "$plugin_out/Cargo.toml"
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}" cargo run --offline --manifest-path "$plugin_out/Cargo.toml"

if [ -n "${LUAU_ANALYZE:-}" ]; then
    "$LUAU_ANALYZE" crates/core/luau/runtime/*.luau crates/core/luau/ui.luau crates/cli/sdk/*.luau
    for project in examples/workbench examples/hello.luau examples/async.luau examples/desktop examples/web; do
        cargo run -q --locked -p louvre-cli -- check "$project" --types
    done
else
    echo "SDK static analysis skipped. Set LUAU_ANALYZE to run it."
    for project in examples/workbench examples/hello.luau examples/async.luau examples/desktop examples/web; do
        cargo run -q --locked -p louvre-cli -- check "$project"
    done
fi
