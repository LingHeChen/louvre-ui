#!/bin/sh
# Run from any working directory. No sibling checkout is required.
set -eu
cd "$(dirname "$0")/.."
mode=${1:---desktop}
case "$mode" in
    --core) set -- -p luau-ui -p ui-demos ;;
    --desktop) set -- --workspace --all-features ;;
    *) echo "usage: scripts/check.sh [--core|--desktop]" >&2; exit 2 ;;
esac

cargo fmt --all -- --check
deps=$(cargo tree --locked -p luau-ui --edges normal,build --prefix none --format '{p}')
if printf '%s\n' "$deps" | grep -E '^(gpui|luau-ui-gpui|ui-demos|egui|accesskit) '; then
    echo "unexpected desktop or demo dependency in the core library" >&2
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
luau-ui = { path = "../../crates/core" }

[profile.dev]
debug = 0
incremental = false
TOML
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}" cargo run --offline --manifest-path "$out/Cargo.toml"

if [ -n "${LUAU_ANALYZE:-}" ]; then
    "$LUAU_ANALYZE" crates/core/luau/runtime/*.luau crates/core/luau/ui.luau
elif command -v luau-analyze >/dev/null 2>&1; then
    luau-analyze crates/core/luau/runtime/*.luau crates/core/luau/ui.luau
else
    echo "SDK static analysis skipped. Set LUAU_ANALYZE to run it."
fi
