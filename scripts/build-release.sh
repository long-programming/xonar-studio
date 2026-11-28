#!/bin/sh
# Build at the repository root, preserving a caller-supplied Cargo target directory.
set -eu
cd "$(dirname "$0")/.."
export CARGO_INCREMENTAL=0
export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-0}
cargo_registry=${CARGO_HOME:-"$HOME/.cargo"}/registry/src
# Cargo's encoded format also handles checkout and registry paths containing spaces.
sep=$(printf '\037')
flags="${CARGO_ENCODED_RUSTFLAGS:-}"
if [ -z "$flags" ] && [ -n "${RUSTFLAGS:-}" ]; then
    flags=$(printf '%s' "$RUSTFLAGS" | tr -s ' ' '\037')
fi
export CARGO_ENCODED_RUSTFLAGS="${flags:+$flags$sep}--remap-path-prefix=$(pwd -P)=/src/xonar-studio${sep}--remap-path-prefix=$cargo_registry=/src/cargo-registry"
exec cargo build --release --locked "$@" -p xonarctl
