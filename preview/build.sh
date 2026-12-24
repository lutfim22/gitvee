#!/usr/bin/env sh
set -eu

cd "$(dirname "$0")/.."
target_dir=${CARGO_TARGET_DIR:-target}
output_dir=${1:-"$target_dir/web-preview"}

if [ "$(wasm-bindgen --version)" != 'wasm-bindgen 0.2.130' ]; then
    echo 'Install wasm-bindgen CLI 0.2.130 to match Cargo.lock.' >&2
    exit 1
fi

checkout_sha=$(git rev-parse --verify HEAD 2>/dev/null || true)
revision=${VERCEL_GIT_COMMIT_SHA:-"$checkout_sha"}
if [ "${VERCEL:-}" = 1 ]; then
    if [ -z "${VERCEL_GIT_COMMIT_SHA:-}" ]; then
        echo 'Expose VERCEL_GIT_COMMIT_SHA to preview builds in the Vercel project settings.' >&2
        exit 1
    fi
    if [ -n "$checkout_sha" ] && [ "$checkout_sha" != "$revision" ]; then
        echo 'The Vercel revision differs from the checked-out Git revision.' >&2
        exit 1
    fi
fi
case "$revision" in
    *[!0-9a-f]*) revision_length=invalid ;;
    *) revision_length=${#revision} ;;
esac
case "$revision_length" in
    0|40|64) ;;
    *)
        echo 'Invalid Git revision for the web preview.' >&2
        exit 1
        ;;
esac

cargo build --locked --release --target wasm32-unknown-unknown \
    --features web-preview --bin gitvee-web-preview

mkdir -p "$output_dir"
wasm-bindgen --target web --remove-name-section --remove-producers-section \
    --out-dir "$output_dir" --out-name gitvee_preview \
    "$target_dir/wasm32-unknown-unknown/release/gitvee-web-preview.wasm"

cargo about generate --locked --fail --target wasm32-unknown-unknown --features web-preview \
    -o "$output_dir/THIRD_PARTY_LICENSES.txt" docs/THIRD_PARTY.hbs
sed "s/@GITVEE_PREVIEW_SHA@/$revision/g" preview/index.html > "$output_dir/index.html"
cp preview/fonts/*-OFL.txt "$output_dir/"
cp LICENSE "$output_dir/GitVee-LICENSE.txt"
