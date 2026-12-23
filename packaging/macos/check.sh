#!/bin/bash
# Checks a macOS binary that was just built, for release.yml and release.sh alike.
# Usage, in the sources it was built from, with the environment of the build:
#   MACOSX_DEPLOYMENT_TARGET=11.0 packaging/macos/check.sh <target> <target-dir>
set -euo pipefail

target=$1
target_dir=$2
macos=$MACOSX_DEPLOYMENT_TARGET
bin=$target_dir/$target/release/rowq

die() {
    echo "error: $*" >&2
    exit 1
}

# The macOS versions named in a binary or a library of objects, each once.
# LC_BUILD_VERSION says "minos", the older LC_VERSION_MIN_MACOSX says "version".
versions() {
    otool -l "$1" | awk '
        $1 == "cmd" { old = ($2 == "LC_VERSION_MIN_MACOSX") }
        $1 == "minos" || (old && $1 == "version") { print $2 }' | sort -u
}

arch=${target%%-*}
[ "$(lipo -archs "$bin")" = "${arch/aarch64/arm64}" ] || die "$bin is not for $arch"

found=$(versions "$bin")
[ "$found" = "$macos" ] || die "$bin is for macOS '$found', not $macos"

# The version in the binary is the linker's and says nothing of the C and C++ inside: DuckDB
# built for a newer macOS calls functions an older one lacks, and rowq does not start there.
# Nothing is built here: cargo names the directories of the build that is there.
dirs=$(cargo +stable build --release --locked --target-dir "$target_dir" --target "$target" \
    --message-format=json-render-diagnostics |
    jq -r 'select(.reason == "build-script-executed").out_dir')
checked=0
while IFS= read -r dir; do
    for lib in "$dir"/*.a; do
        [ -f "$lib" ] || continue
        checked=$((checked + 1))
        for version in $(versions "$lib"); do
            newest=$(printf '%s\n' "$version" "$macos" | sort -V | tail -n 1)
            [ "$newest" = "$macos" ] || die "$lib is built for macOS $version, not $macos"
        done
    done
done <<<"$dirs"
[ "$checked" -gt 0 ] || die "no C or C++ library of the build was found to check"

foreign=$(otool -L "$bin" | tail -n +2 | grep -vE '^[[:space:]]+(/usr/lib/|/System/)' || true)
[ -z "$foreign" ] || die "$bin needs libraries macOS does not have: $foreign"

# Rosetta runs the Intel one.
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
[ "$("$bin" --version)" = "rowq $version" ] || die "$bin --version is not $version"

echo "$bin runs on macOS $macos and newer ($checked C and C++ libraries checked)"
