#!/usr/bin/env sh
set -eu

cd "$(dirname "$0")/.."
target_dir=${CARGO_TARGET_DIR:-target}
output_dir=${1:-"$target_dir/web-preview"}

if [ "$(wasm-bindgen --version)" != 'wasm-bindgen 0.2.130' ]; then
    echo 'Install wasm-bindgen CLI 0.2.130 to match Cargo.lock.' >&2
    exit 1
fi

cargo build --locked --release --target wasm32-unknown-unknown \
    --features web-preview --bin gitvee-web-preview

mkdir -p "$output_dir"
wasm-bindgen --target web --remove-name-section --remove-producers-section \
    --out-dir "$output_dir" --out-name gitvee_preview \
    "$target_dir/wasm32-unknown-unknown/release/gitvee-web-preview.wasm"

cargo about generate --locked --fail --target wasm32-unknown-unknown --features web-preview \
    -o "$output_dir/THIRD_PARTY_LICENSES.txt" docs/THIRD_PARTY.hbs
cp preview/index.html preview/fonts/*-OFL.txt "$output_dir/"
cp LICENSE "$output_dir/GitVee-LICENSE.txt"
