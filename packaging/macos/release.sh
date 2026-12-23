#!/bin/bash
# Builds the macOS half of a release on this Mac, for when GitHub has no macOS machine to
# give.  Usage: packaging/macos/release.sh vX.Y.Z [--publish]
#
# Without --publish it builds, checks and packages both targets and never talks to GitHub.
# With --publish it also adds the archives to the draft release.yml left (see README.md
# here), rewrites SHA256SUMS over all the files, publishes the release and starts apt.yml.
set -euo pipefail

REPO=denisotree/rowq
BIN_NAME=rowq
# target:oldest macOS it runs on.  The versions are rustc's defaults, which the CI binaries
# have in their headers; named here because C++ is otherwise built for the version of the SDK.
TARGETS="aarch64-apple-darwin:11.0 x86_64-apple-darwin:10.12"
LINUX_TARGETS="aarch64-unknown-linux-gnu x86_64-unknown-linux-gnu"

die() {
    echo "error: $*" >&2
    exit 1
}
say() { echo "==> $*"; }

TAG=${1:-}
[[ $TAG =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "usage: $0 vX.Y.Z [--publish]"
case "$#:${2:-}" in
    1:) PUBLISH=false ;;
    2:--publish) PUBLISH=true ;;
    *) die "usage: $0 vX.Y.Z [--publish]" ;;
esac

[ "$(uname -s)" = Darwin ] || die "macOS binaries are built on a Mac"
cd "$(dirname "$0")/../.."

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
[ "v$version" = "$TAG" ] || die "Cargo.toml is at $version, not at $TAG"

require_draft() {
    local draft
    draft=$(gh release view "$TAG" -R "$REPO" --json isDraft --jq .isDraft) ||
        die "no release for $TAG: run release.yml by hand on the tag first"
    [ "$draft" = true ] || die "$TAG is already published: its files stay as they are"
}

# A run still going would replace these files with its own, or publish the draft.
require_no_run() {
    local runs
    runs=$(gh run list -R "$REPO" -w release.yml -b "$TAG" --json databaseId,status \
        --jq '.[] | select(.status != "completed") | .databaseId') || die "cannot list the runs"
    [ -z "$runs" ] || die "release.yml is still running for $TAG: "$runs
}

if $PUBLISH; then
    [ -z "$(git status --porcelain --untracked-files=no)" ] || die "there are uncommitted changes"
    commit=$(gh api "repos/$REPO/commits/$TAG" --jq .sha) || die "GitHub has no tag $TAG"
    [ "$(git rev-parse HEAD)" = "$commit" ] || die "HEAD is not $TAG ($commit)"
    require_draft
    require_no_run
fi

dist=target/macos-release/$TAG
rm -rf "$dist"
mkdir -p "$dist"

# As in release.yml.
export CARGO_INCREMENTAL=0
export RUSTFLAGS="-C debuginfo=0"
# DuckDB uses the aligned operator new of macOS 10.13, and clang refuses it for 10.12 unless
# told it is there. The CI binary needs it just the same: its C++ is built for the SDK.
export CXXFLAGS_x86_64_apple_darwin="-faligned-allocation"

for entry in $TARGETS; do
    target=${entry%%:*}
    macos=${entry#*:}
    say "Building $target for macOS $macos and newer"
    rustup target add --toolchain stable "$target"
    MACOSX_DEPLOYMENT_TARGET=$macos \
        cargo +stable build --release --locked --target-dir target --target "$target"

    bin=target/$target/release/$BIN_NAME
    arch=${target%%-*}
    [ "$(lipo -archs "$bin")" = "${arch/aarch64/arm64}" ] || die "$bin is not for $arch"
    # LC_BUILD_VERSION says "minos", the older LC_VERSION_MIN_MACOSX says "version".
    found=$(vtool -show-build "$bin" | awk '
        $1 == "cmd" { old = ($2 == "LC_VERSION_MIN_MACOSX") }
        $1 == "minos" || (old && $1 == "version") { print $2; exit }')
    [ "$found" = "$macos" ] || die "$bin needs macOS '$found', not $macos"
    foreign=$(otool -L "$bin" | tail -n +2 | grep -vE '^[[:space:]]+(/usr/lib/|/System/)' || true)
    [ -z "$foreign" ] || die "$bin needs libraries macOS does not have: $foreign"
    # Rosetta runs the Intel one.
    [ "$("$bin" --version)" = "$BIN_NAME $version" ] || die "$bin --version is not $version"

    # Same names, contents and modes as the Package step of release.yml, whatever the umask
    # here; without this Mac's extended attributes and account name.
    staging=$BIN_NAME-$TAG-$target
    mkdir -m 755 "$dist/$staging"
    install -m 755 "$bin" "$dist/$staging/"
    install -m 644 README.md LICENSE "$dist/$staging/"
    COPYFILE_DISABLE=1 tar --no-xattrs --uname runner --gname staff \
        -C "$dist" -czf "$dist/$staging.tar.gz" "$staging"
    rm -r "${dist:?}/$staging"
done

say "Built:"
(cd "$dist" && shasum -a 256 -- *.tar.gz)
if ! $PUBLISH; then
    say "Dry run: nothing was sent. The archives are in $dist"
    exit 0
fi

# The build took a while.
require_draft
require_no_run

say "Checking the Linux files of the draft"
gh release download "$TAG" -R "$REPO" --dir "$dist" \
    --pattern '*-linux-gnu.tar.gz' --pattern '*.deb' --pattern SHA256SUMS
cd "$dist"
for target in $LINUX_TARGETS; do
    [ -f "$BIN_NAME-$TAG-$target.tar.gz" ] || die "the draft has no archive for $target"
done
for arch in amd64 arm64; do
    ls ./*"_$arch.deb" >/dev/null 2>&1 || die "the draft has no .deb for $arch"
done
for file in *-linux-gnu.tar.gz *.deb; do
    grep -qF "  $file" SHA256SUMS || die "SHA256SUMS of the draft does not name $file"
done
# A second attempt finds the macOS archives of the first in it.
grep -v -- '-apple-darwin' SHA256SUMS | shasum -a 256 -c - || die "the Linux files are damaged"

rm SHA256SUMS
shasum -a 256 -- * >.sums
mv .sums SHA256SUMS

say "Uploading"
gh release upload "$TAG" -R "$REPO" --clobber ./*-apple-darwin.tar.gz SHA256SUMS

wanted=$(shasum -a 256 -- * | sort)
uploaded=$(gh release view "$TAG" -R "$REPO" --json assets \
    --jq '.assets[] | (.digest | ltrimstr("sha256:")) + "  " + .name' | sort)
[ "$wanted" = "$uploaded" ] || die "not published, the draft holds other files:
$uploaded
instead of:
$wanted"

say "Publishing"
gh release edit "$TAG" -R "$REPO" --draft=false
gh workflow run apt.yml -R "$REPO" -f tag="$TAG" ||
    die "$TAG is published, but apt.yml did not start: gh workflow run apt.yml -f tag=$TAG"
say "Published $TAG; apt.yml is publishing the .deb files"
