#!/usr/bin/env sh
set -eu

cd "$(dirname "$0")/.."

case "$(uname -s):$(uname -m)" in
    Linux:x86_64) ;;
    *)
        echo 'The hosted preview bootstrap requires a Linux x64 build host.' >&2
        exit 1
        ;;
esac

tools_dir="$PWD/target/vercel-tools"
export CARGO_HOME="$tools_dir/cargo"
export RUSTUP_HOME="$tools_dir/rustup"
export CARGO_TARGET_DIR="$PWD/target"
export PATH="$CARGO_HOME/bin:$tools_dir/bin:$PATH"

mkdir -p "$CARGO_HOME/bin" "$tools_dir/bin"
downloads=$(mktemp -d "$tools_dir/downloads.XXXXXX")
trap 'rm -rf "$downloads"' EXIT

download_checked() {
    url=$1
    checksum=$2
    destination=$3
    curl --fail --silent --show-error --location --retry 2 "$url" -o "$destination"
    printf '%s  %s\n' "$checksum" "$destination" | sha256sum -c -
}

install_archived_tool() {
    repo=$1
    version=$2
    tool=$3
    checksum=$4
    if [ -x "$tools_dir/bin/$tool" ]; then
        return
    fi

    release="$tool-$version-x86_64-unknown-linux-musl"
    archive="$downloads/$release.tar.gz"
    download_checked "https://github.com/$repo/releases/download/$version/$release.tar.gz" \
        "$checksum" "$archive"
    tar -xzf "$archive" -C "$downloads"
    install -m 755 "$downloads/$release/$tool" "$tools_dir/bin/$tool"
}

if [ ! -x "$CARGO_HOME/bin/rustup" ]; then
    download_checked \
        'https://static.rust-lang.org/rustup/archive/1.29.4/x86_64-unknown-linux-gnu/rustup-init' \
        'dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13' \
        "$downloads/rustup-init"
    chmod +x "$downloads/rustup-init"
    "$downloads/rustup-init" -y --no-modify-path --default-toolchain none
fi

rust_version=$(awk -F '"' '/^channel[[:space:]]*=/ { print $2 }' rust-toolchain.toml)
export RUSTUP_TOOLCHAIN="$rust_version"
rustup toolchain install "$rust_version" --profile minimal --target wasm32-unknown-unknown --no-self-update
install_archived_tool wasm-bindgen/wasm-bindgen 0.2.130 wasm-bindgen \
    9687f3bb551b9f66f37ed32a40d7913a00f7962db653054e56857bc306c3227f
install_archived_tool EmbarkStudios/cargo-about 0.9.3 cargo-about \
    3ad1e94ea1e63d69d1961f4fb15ccbbe9575d906111f96d2cb4dce6df48f71b4

sh preview/build.sh "$PWD/target/web-preview"
